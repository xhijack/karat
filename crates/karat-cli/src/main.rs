//! Binary `karat`. M0: hanya `karat serve` yang menjawab `/api/method/ping`.

use clap::{Parser, Subcommand};
use std::net::SocketAddr;

#[derive(Parser)]
#[command(name = "karat", version, about = "Server Frappe-compatible dalam Rust")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Jalankan server HTTP (dan nanti realtime).
    Serve {
        #[arg(long, env = "KARAT_BIND", default_value = "127.0.0.1:8021")]
        bind: SocketAddr,
    },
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

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    match Cli::parse().command {
        Command::Serve { bind } => {
            let listener = tokio::net::TcpListener::bind(bind).await?;
            tracing::info!(%bind, "karat serve");
            karat_http::serve(listener, shutdown_signal()?).await?;
        }
    }
    Ok(())
}
