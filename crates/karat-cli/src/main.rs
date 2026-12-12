//! Binary `karat`. Composition root (docs/m1/decisions.md, "Kontrak antar-tahap"): memanggil `register()` dan
//! `routes()` setiap crate fitur, lalu menjalankan `karat serve`.

use clap::{Parser, Subcommand};
use karat_http::{AppConfig, AppState, Registry};
use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "karat", version, about = "Server Frappe-compatible dalam Rust")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Jalankan server HTTP (dan nanti realtime).
    Serve(ServeArgs),
}

#[derive(clap::Args, Debug)]
struct ServeArgs {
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
    bind: Vec<SocketAddr>,
    /// Direktori sites (`common_site_config.json`, `<site>/site_config.json`).
    #[arg(long, env = "KARAT_SITES", default_value = "var/sites")]
    sites: PathBuf,
    /// Direktori aset Desk hasil bench build.
    #[arg(long, env = "KARAT_ASSETS", default_value = "var/assets")]
    assets: PathBuf,
    /// Direktori source app (D-3).
    #[arg(long, env = "KARAT_APPS", default_value = "var/apps")]
    apps: PathBuf,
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
    db_max_connections: u32,
}

/// Nilai `KARAT_DB_MAX_CONNECTIONS` (`--db-max-connections`) yang ditolak saat start (K18).
#[derive(Debug, Clone, PartialEq, Eq)]
enum PoolSizeError {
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
fn parse_pool_size(s: &str) -> Result<u32, PoolSizeError> {
    match s.parse::<u32>() {
        Ok(0) => Err(PoolSizeError::Zero),
        Ok(n) => Ok(n),
        Err(_) => Err(PoolSizeError::NotANumber(s.to_owned())),
    }
}

/// Semua crate fitur mendaftarkan method, lapisan sesi, dan halaman web.
fn registry() -> Registry {
    let mut reg = Registry::new();
    // M3-D2: registri controller karat-doc (ADR 0004); sudah terpasang bila registry() dipanggil ulang (uji).
    let _ = karat_doc::controller::install(karat_doc::controller::ControllerRegistry::builtin());
    karat_sdk::register(&mut reg);
    karat_auth::register(&mut reg);
    // M2-D7: Activity Log login/logout (karat-auth) ditulis karat-doc lewat jembatan AuthEvents.
    reg.auth_events(std::sync::Arc::new(
        karat_doc::activity_log::ActivityLogEvents,
    ));
    // M2-D7: layanan permission untuk crate di bawah karat-perm (handle_does_not_exist_error, kanban form meta).
    reg.perm_bridge(std::sync::Arc::new(karat_perm::Bridge));
    karat_meta::register(&mut reg);
    karat_desk::register(&mut reg);
    karat_realtime::register(&mut reg);
    reg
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

async fn serve(args: ServeArgs) -> anyhow::Result<()> {
    for (name, dir) in [
        ("sites", &args.sites),
        ("assets", &args.assets),
        ("apps", &args.apps),
    ] {
        if !dir.is_dir() {
            tracing::warn!(dir = %dir.display(), "direktori {name} tidak ada (make karat-env)");
        }
    }
    // www §5.4: template upstream yang tidak bisa dikompilasi minijinja harus gagal saat start, bukan saat
    // request pertama. Tanpa source app/aset (belum make karat-env) hanya peringatan di atas.
    if args.apps.is_dir() && args.assets.is_dir() {
        karat_desk::www::env::build(
            karat_core::AppFiles::new(args.apps.clone()),
            args.assets.clone(),
            &karat_sdk::hooks::KNOWN_APPS.map(str::to_owned),
        )
        .map_err(|e| anyhow::anyhow!("template www tidak valid: {e}"))?;
    }
    warn_if_redis_unreachable(&args.sites).await;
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
        sites: args.sites,
        assets: args.assets,
        apps: args.apps,
        server_name,
        db_max_connections: args.db_max_connections,
        ..AppConfig::default()
    };
    let state = AppState::new(config, registry()).map_err(|errors| {
        anyhow::anyhow!(
            "registry tidak valid: {}",
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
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

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    match Cli::parse().command {
        Command::Serve(args) => serve(args).await?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> ServeArgs {
        match Cli::try_parse_from(args) {
            Ok(Cli {
                command: Command::Serve(a),
            }) => a,
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn bind_default_dual_stack() {
        // KARAT_BIND dari lingkungan pengembang akan mengubah default; uji ini hanya bermakna tanpa env itu.
        if std::env::var_os("KARAT_BIND").is_some() {
            return;
        }
        let a = parse(&["karat", "serve"]);
        assert_eq!(
            a.bind,
            [
                "127.0.0.1:8021".parse::<SocketAddr>().unwrap(),
                "[::1]:8021".parse().unwrap()
            ]
        );
    }

    #[test]
    fn bind_berulang_dan_koma() {
        let a = parse(&[
            "karat",
            "serve",
            "--bind",
            "127.0.0.1:18100",
            "--bind",
            "[::1]:18100,127.0.0.1:18101",
            "--sites",
            "x/sites",
        ]);
        assert_eq!(a.bind.len(), 3);
        assert_eq!(a.sites, PathBuf::from("x/sites"));
    }

    /// K18: tanpa env/flag pool bawaan tetap `DEFAULT_MAX_CONNECTIONS`; flag diteruskan apa adanya.
    #[test]
    fn pool_db_bawaan_dan_flag() {
        if std::env::var_os("KARAT_DB_MAX_CONNECTIONS").is_none() {
            assert_eq!(
                parse(&["karat", "serve"]).db_max_connections,
                karat_db::DEFAULT_MAX_CONNECTIONS
            );
        }
        let a = parse(&["karat", "serve", "--db-max-connections", "8"]);
        assert_eq!(a.db_max_connections, 8);
    }

    /// K18: nilai tidak valid ditolak dengan error bertipe (start gagal), bukan dibulatkan diam-diam.
    #[test]
    fn pool_db_tidak_valid_ditolak() {
        assert_eq!(parse_pool_size("8"), Ok(8));
        assert_eq!(parse_pool_size("4294967295"), Ok(u32::MAX));
        assert_eq!(parse_pool_size("0"), Err(PoolSizeError::Zero));
        for bad in ["", "-1", "8.0", "delapan", " 8", "4294967296"] {
            assert_eq!(
                parse_pool_size(bad),
                Err(PoolSizeError::NotANumber(bad.to_owned())),
                "{bad:?}"
            );
        }
        for bad in ["0", "x"] {
            let Err(e) = Cli::try_parse_from(["karat", "serve", "--db-max-connections", bad])
            else {
                panic!("{bad} diterima");
            };
            assert_eq!(e.kind(), clap::error::ErrorKind::ValueValidation, "{bad}");
            assert!(e.to_string().contains("ukuran pool DB"), "{e}");
        }
    }

    #[test]
    fn registry_komposisi_valid() {
        let config = AppConfig::default();
        assert!(AppState::new(config, registry()).is_ok());
    }

    /// Activity Log login/logout (karat-auth `feed`) hanya ditulis bila jembatan AuthEvents terpasang.
    #[test]
    fn registry_memasang_auth_events() {
        assert!(registry().get_auth_events().is_some());
    }

    /// `handle_does_not_exist_error` dan `__kanban_column_fields` butuh jembatan permission (M2-D7).
    #[test]
    fn registry_memasang_perm_bridge() {
        assert!(registry().get_perm_bridge().is_some());
    }
}
