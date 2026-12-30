//! `karat serve`: the HTTP and realtime server (FR-HTTP, FR-RT). Moved out of `main.rs` when `karat-cli` became a lib +
//! bin (M5 S5, cli C1); the behaviour is unchanged except for the default job queue (`KARAT_JOBS_BACKEND`, M5-D9 g),
//! which the composition [`crate::registry`] installs.

use crate::app_config::{app_config, check_sources};
use crate::mariadb::shlex_quote;
use crate::{CliError, GlobalOpts};
use karat_core::SiteConfig;
use karat_http::{AppConfig, AppState};
use std::net::SocketAddr;
use std::path::Path;
use tokio::net::TcpListener;

#[derive(clap::Args, Debug)]
pub struct ServeArgs {
    /// Bind address, repeatable. The env `KARAT_BIND` holds a comma-separated list (D-10).
    #[arg(
        long = "bind",
        env = "KARAT_BIND",
        value_delimiter = ',',
        default_values_t = [
            SocketAddr::from(([127, 0, 0, 1], 8021)),
            SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, 8021)),
        ]
    )]
    pub bind: Vec<SocketAddr>,
    /// MariaDB pool size per site (K18, docs/m3/handoff-keputusan.md). Default `karat_db::DEFAULT_MAX_CONNECTIONS`; the
    /// difftest harness sets it to the number of concurrent requests of the oracle (gunicorn `workers × threads`). An
    /// invalid value makes the start fail.
    #[arg(
        long = "db-max-connections",
        env = "KARAT_DB_MAX_CONNECTIONS",
        value_name = "N",
        default_value_t = karat_db::DEFAULT_MAX_CONNECTIONS,
        value_parser = parse_pool_size
    )]
    pub db_max_connections: u32,
}

/// A `KARAT_DB_MAX_CONNECTIONS` value (`--db-max-connections`) that is rejected at start (K18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PoolSizeError {
    /// Not an unsigned decimal integer that fits in `u32`.
    NotANumber(String),
    /// Zero: a pool without connections cannot open a request transaction (`Sites::with_max_connections` would silently
    /// raise it to 1, so it is rejected here to make the wrong setting visible).
    Zero,
}

impl std::fmt::Display for PoolSizeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotANumber(v) => write!(f, "DB pool size must be a positive integer, not `{v}`"),
            Self::Zero => f.write_str("DB pool size must be at least 1"),
        }
    }
}

impl std::error::Error for PoolSizeError {}

/// Typed validation of the pool size (K18).
pub fn parse_pool_size(s: &str) -> Result<u32, PoolSizeError> {
    match s.parse::<u32>() {
        Ok(0) => Err(PoolSizeError::Zero),
        Ok(n) => Ok(n),
        Err(_) => Err(PoolSizeError::NotANumber(s.to_owned())),
    }
}

/// Routes outside the Frappe request cycle (assets, socket.io).
fn extra_routes(realtime: &karat_realtime::Realtime) -> Vec<axum::Router<AppState>> {
    vec![karat_desk::routes(), realtime.routes()]
}

/// NFR-3: stop accepting connections on SIGINT or SIGTERM (docker stop, systemd),
/// then wait for the running requests. The handlers are registered before serve so that
/// a failed registration becomes an error, not an immediate shutdown.
#[cfg(unix)]
fn shutdown_signal() -> std::io::Result<impl std::future::Future<Output = ()> + Send + 'static> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut int = signal(SignalKind::interrupt())?;
    let mut term = signal(SignalKind::terminate())?;
    Ok(async move {
        tokio::select! {
            _ = int.recv() => {}
            _ = term.recv() => {}
        }
        tracing::info!("stop signal received, waiting for running requests to finish");
    })
}

#[cfg(not(unix))]
fn shutdown_signal() -> std::io::Result<impl std::future::Future<Output = ()> + Send + 'static> {
    Ok(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            tracing::info!("stop signal received, waiting for running requests to finish");
        }
    })
}

/// Binds all addresses. An address that is not available on the host (e.g. IPv6 is off) is skipped with a warning as
/// long as at least one address succeeds; any other error (port in use) makes the start fail.
async fn bind_all(addrs: &[SocketAddr]) -> anyhow::Result<Vec<tokio::net::TcpListener>> {
    let mut listeners = Vec::new();
    let mut unavailable = Vec::new();
    for addr in addrs {
        match tokio::net::TcpListener::bind(addr).await {
            Ok(l) => listeners.push(l),
            Err(e) if e.kind() == std::io::ErrorKind::AddrNotAvailable => {
                tracing::warn!(%addr, error = %e, "bind address not available, skipped");
                unavailable.push(*addr);
            }
            Err(e) => return Err(anyhow::anyhow!("bind {addr}: {e}")),
        }
    }
    if listeners.is_empty() {
        anyhow::bail!("no address can be bound: {unavailable:?}");
    }
    Ok(listeners)
}

/// M2-D1: Karat's Redis cache is fail-open (Redis down = cache miss, like `RedisWrapper`), so an unreachable Redis
/// or an unset `redis_cache` (upstream default `redis://127.0.0.1:13311`) does not show up
/// as an error. Log it once at start.
async fn warn_if_redis_unreachable(sites: &std::path::Path) {
    let url = match karat_core::config::common_site_config(sites) {
        Ok(common) => common.str("redis_cache").unwrap_or_default().to_owned(),
        Err(e) => {
            tracing::warn!(error = %e, "common_site_config.json is unreadable; redis_cache not checked");
            return;
        }
    };
    if let Err(e) = karat_db::cache::ping_url(&url).await {
        tracing::warn!(
            url = %karat_db::cache::redact_url(&url),
            error = %e,
            "Redis cache unreachable at start; the cache is skipped (fail-open) until it connects (make redis-up)"
        );
    }
}

/// The address of `site` in links that are made without a request (email from a job, a forgot-password link), if it may
/// not open: the config names no address, and the result is `http` without a port while the server is not on
/// port 80 or 443. The same as Frappe. An `https` address comes from a certificate in the config, so that site is
/// behind a proxy.
fn unreachable_url(config: &SiteConfig, site: &str, port: u16) -> Option<String> {
    if config.truthy("host_name") || config.truthy("hostname") || [80, 443].contains(&port) {
        return None;
    }
    let url = karat_core::urls::config_url(config, site);
    (url == format!("http://{site}")).then_some(url)
}

/// One warning per site whose email links may not open ([`unreachable_url`]).
pub(crate) fn warn_missing_host_names(sites: &Path, names: &[String], listeners: &[TcpListener]) {
    let Some(Ok(addr)) = listeners.first().map(TcpListener::local_addr) else {
        return;
    };
    let port = addr.port();
    let dir = std::path::absolute(sites).unwrap_or_else(|_| sites.to_owned());
    let dir = shlex_quote(&dir.to_string_lossy());
    for site in names {
        // An unreadable config is reported when that site is opened.
        let Ok(config) = karat_core::config::site_config(sites, Some(site)) else {
            continue;
        };
        if let Some(url) = unreachable_url(&config, site, port) {
            tracing::warn!(
                %site,
                "links in emails use {url}, without port {port}. If the site is opened directly on that port, run: \
                 karat --sites {dir} --site {site} set-config host_name {url}:{port}. If it is behind a proxy, set its \
                 public address, for example https://erp.example.com"
            );
        }
    }
}

/// `karat serve`.
pub async fn serve(opts: &GlobalOpts, args: ServeArgs) -> anyhow::Result<()> {
    if !opts.sites.is_dir() {
        tracing::warn!(dir = %opts.sites.display(), "the sites directory does not exist (make karat-env)");
    }
    let config = app_config(opts, args.db_max_connections);
    check_sources(&config)?;
    warn_if_redis_unreachable(&opts.sites).await;
    let registry = crate::composed_registry(opts)?;
    let listeners = bind_all(&args.bind).await?;
    let server_name = listeners
        .first()
        .and_then(|l| l.local_addr().ok())
        .map_or_else(|| "127.0.0.1".to_owned(), |a| a.ip().to_string());
    tracing::info!(
        db_max_connections = args.db_max_connections,
        "MariaDB pool size per site"
    );
    let config = AppConfig {
        server_name,
        ..config
    };
    let state = AppState::new(config, registry).map_err(CliError::from_registry)?;
    let names = crate::sites::all_sites(&opts.sites).unwrap_or_default();
    warn_missing_host_names(&opts.sites, &names, &listeners);
    // M5-D9 g (S10): a Redis queue without a worker for its site -> WARN once after 30 seconds.
    if karat_jobs::JobsBackend::from_env().is_ok_and(|b| b == karat_jobs::JobsBackend::Redis) {
        karat_jobs::worker::spawn_worker_watch(state.clone(), names);
    }
    for l in &listeners {
        if let Ok(addr) = l.local_addr() {
            tracing::info!(%addr, "karat serve");
        }
    }
    // Socket.IO (D12 of the SPEC) in the same process; its connections are closed first on shutdown so that long-polls
    // and websockets do not hold up the graceful shutdown (NFR-3).
    let realtime = karat_realtime::Realtime::new(karat_realtime::RealtimeConfig::default())?;
    // M4-D10: one `<db>|events` subscriber bridge per process (karat_realtime::register registers the publisher).
    realtime.start_bridge(&state);
    let router = karat_http::app(state, extra_routes(&realtime));
    let signal = shutdown_signal()?;
    let shutdown = async move {
        signal.await;
        realtime.close().await;
    };
    karat_http::serve(listeners, router, shutdown).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn site_without_address() {
        let url = |config: &str, port| {
            let config = SiteConfig(serde_json::from_str(config).unwrap());
            unreachable_url(&config, "a.localhost", port)
        };
        for config in [
            "{}",
            r#"{"host_name": ""}"#,
            // Without `developer_mode` this port is not used in links.
            r#"{"webserver_port": 8021}"#,
            // A production bench config: the port is never added.
            r#"{"http_port": 8021, "restart_supervisor_on_update": 1}"#,
        ] {
            let found = url(config, 8021);
            assert_eq!(found.as_deref(), Some("http://a.localhost"), "{config}");
            assert_eq!(url(config, 80), None);
            assert_eq!(url(config, 443), None);
        }
        for config in [
            r#"{"host_name": "https://erp.example.com"}"#,
            r#"{"hostname": "erp.example.com"}"#,
            r#"{"http_port": 8021}"#,
            r#"{"webserver_port": 8021, "developer_mode": 1}"#,
            r#"{"ssl_certificate": "/x.pem"}"#,
            r#"{"wildcard": {"domain": "localhost", "ssl_certificate": "/x.pem"}}"#,
        ] {
            assert_eq!(url(config, 8021), None, "{config}");
        }
    }
}
