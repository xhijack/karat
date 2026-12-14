//! `karat serve`: server HTTP dan realtime (FR-HTTP, FR-RT). Dipindah dari `main.rs` saat `karat-cli` menjadi lib + bin
//! (M5 S5, cli C1); perilaku tidak berubah kecuali antrean job bawaan (`KARAT_JOBS_BACKEND`, M5-D9 g) yang dipasang
//! komposisi [`crate::registry`].

use crate::{CliError, GlobalOpts};
use karat_http::{AppConfig, AppState};
use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(clap::Args, Debug)]
pub struct ServeArgs {
    /// Alamat bind, boleh diulang. Env `KARAT_BIND` berisi daftar dipisah koma (D-10).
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
    /// Direktori aset Desk hasil bench build.
    #[arg(long, env = "KARAT_ASSETS", default_value = "var/assets")]
    pub assets: PathBuf,
    /// Ukuran pool MariaDB per site (K18, docs/m3/handoff-keputusan.md). Bawaan
    /// `karat_db::DEFAULT_MAX_CONNECTIONS`; harness difftest menyamakannya dengan jumlah request serentak oracle
    /// (gunicorn `workers × threads`). Nilai tidak valid menggagalkan start.
    #[arg(
        long = "db-max-connections",
        env = "KARAT_DB_MAX_CONNECTIONS",
        value_name = "N",
        default_value_t = karat_db::DEFAULT_MAX_CONNECTIONS,
        value_parser = parse_pool_size
    )]
    pub db_max_connections: u32,
}

/// Nilai `KARAT_DB_MAX_CONNECTIONS` (`--db-max-connections`) yang ditolak saat start (K18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PoolSizeError {
    /// Bukan bilangan bulat desimal tak bertanda yang muat di `u32`.
    NotANumber(String),
    /// Nol: pool tanpa koneksi tidak bisa membuka transaksi request (`Sites::with_max_connections` akan diam-diam
    /// menaikkannya ke 1, jadi ditolak di sini supaya salah setelan terlihat).
    Zero,
}

impl std::fmt::Display for PoolSizeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotANumber(v) => write!(
                f,
                "ukuran pool DB harus bilangan bulat positif, bukan `{v}`"
            ),
            Self::Zero => f.write_str("ukuran pool DB minimal 1"),
        }
    }
}

impl std::error::Error for PoolSizeError {}

/// Validasi bertipe ukuran pool (K18).
pub fn parse_pool_size(s: &str) -> Result<u32, PoolSizeError> {
    match s.parse::<u32>() {
        Ok(0) => Err(PoolSizeError::Zero),
        Ok(n) => Ok(n),
        Err(_) => Err(PoolSizeError::NotANumber(s.to_owned())),
    }
}

/// Route di luar siklus request Frappe (aset, socket.io).
fn extra_routes(realtime: &karat_realtime::Realtime) -> Vec<axum::Router<AppState>> {
    vec![karat_desk::routes(), realtime.routes()]
}

/// NFR-3: berhenti menerima koneksi pada SIGINT atau SIGTERM (docker stop, systemd),
/// lalu tunggu request yang sedang berjalan. Handler didaftarkan sebelum serve supaya
/// kegagalan pendaftaran jadi error, bukan shutdown seketika.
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
        tracing::info!("sinyal berhenti diterima, menunggu request berjalan selesai");
    })
}

#[cfg(not(unix))]
fn shutdown_signal() -> std::io::Result<impl std::future::Future<Output = ()> + Send + 'static> {
    Ok(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            tracing::info!("sinyal berhenti diterima, menunggu request berjalan selesai");
        }
    })
}

/// Bind semua alamat. Alamat yang tidak tersedia di host (mis. IPv6 mati) dilewati dengan peringatan selama
/// minimal satu alamat berhasil; error lain (port terpakai) menggagalkan start.
async fn bind_all(addrs: &[SocketAddr]) -> anyhow::Result<Vec<tokio::net::TcpListener>> {
    let mut listeners = Vec::new();
    let mut unavailable = Vec::new();
    for addr in addrs {
        match tokio::net::TcpListener::bind(addr).await {
            Ok(l) => listeners.push(l),
            Err(e) if e.kind() == std::io::ErrorKind::AddrNotAvailable => {
                tracing::warn!(%addr, error = %e, "alamat bind tidak tersedia, dilewati");
                unavailable.push(*addr);
            }
            Err(e) => return Err(anyhow::anyhow!("bind {addr}: {e}")),
        }
    }
    if listeners.is_empty() {
        anyhow::bail!("tidak ada alamat yang bisa di-bind: {unavailable:?}");
    }
    Ok(listeners)
}

/// M2-D1: cache Redis Karat fail-open (Redis mati = cache miss, seperti `RedisWrapper`), jadi Redis yang tidak
/// terjangkau atau `redis_cache` yang tidak diset (default upstream `redis://127.0.0.1:13311`) tidak terlihat
/// sebagai error. Catat sekali saat start.
async fn warn_if_redis_unreachable(sites: &std::path::Path) {
    let url = match karat_core::config::common_site_config(sites) {
        Ok(common) => common.str("redis_cache").unwrap_or_default().to_owned(),
        Err(e) => {
            tracing::warn!(error = %e, "common_site_config.json tidak terbaca; redis_cache tidak dicek");
            return;
        }
    };
    if let Err(e) = karat_db::cache::ping_url(&url).await {
        tracing::warn!(
            url = %karat_db::cache::redact_url(&url),
            error = %e,
            "Redis cache tidak terjangkau saat start; cache dilewati (fail-open) sampai tersambung (make redis-up)"
        );
    }
}

/// `karat serve`.
pub async fn serve(opts: &GlobalOpts, args: ServeArgs) -> anyhow::Result<()> {
    for (name, dir) in [
        ("sites", &opts.sites),
        ("assets", &args.assets),
        ("apps", &opts.apps),
    ] {
        if !dir.is_dir() {
            tracing::warn!(dir = %dir.display(), "direktori {name} tidak ada (make karat-env)");
        }
    }
    // www §5.4: template upstream yang tidak bisa dikompilasi minijinja harus gagal saat start, bukan saat
    // request pertama. Tanpa source app/aset (belum make karat-env) hanya peringatan di atas.
    if opts.apps.is_dir() && args.assets.is_dir() {
        karat_desk::www::env::build(
            karat_core::AppFiles::new(opts.apps.clone()),
            args.assets.clone(),
            &karat_sdk::hooks::KNOWN_APPS.map(str::to_owned),
        )
        .map_err(|e| anyhow::anyhow!("template www tidak valid: {e}"))?;
    }
    warn_if_redis_unreachable(&opts.sites).await;
    let registry = crate::composed_registry(opts)?;
    let listeners = bind_all(&args.bind).await?;
    let server_name = listeners
        .first()
        .and_then(|l| l.local_addr().ok())
        .map_or_else(|| "127.0.0.1".to_owned(), |a| a.ip().to_string());
    tracing::info!(
        db_max_connections = args.db_max_connections,
        "ukuran pool MariaDB per site"
    );
    let config = AppConfig {
        sites: opts.sites.clone(),
        assets: args.assets,
        apps: opts.apps.clone(),
        server_name,
        db_max_connections: args.db_max_connections,
        ..AppConfig::default()
    };
    let state = AppState::new(config, registry).map_err(CliError::from_registry)?;
    // M5-D9 g (S10): antrean Redis tanpa worker untuk site-nya -> WARN sekali sesudah 30 detik.
    if karat_jobs::JobsBackend::from_env().is_ok_and(|b| b == karat_jobs::JobsBackend::Redis) {
        let names = crate::sites::all_sites(&opts.sites).unwrap_or_default();
        karat_jobs::worker::spawn_worker_watch(state.clone(), names);
    }
    for l in &listeners {
        if let Ok(addr) = l.local_addr() {
            tracing::info!(%addr, "karat serve");
        }
    }
    // Socket.IO (D12 SPEC) di proses yang sama; koneksinya ditutup lebih dulu saat shutdown supaya long-poll
    // dan websocket tidak menahan graceful shutdown (NFR-3).
    let realtime = karat_realtime::Realtime::new(karat_realtime::RealtimeConfig::default())?;
    // M4-D10: satu bridge pelanggan `<db>|events` per proses (penerbitnya didaftarkan karat_realtime::register).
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
