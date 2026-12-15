//! `karat dev` (FR-CLI-5 `SPEC.md:392`, M5-D9 f; padanan `bench start` dengan Procfile `web`, `socketio`,
//! `schedule`, `worker`): server HTTP + realtime, worker antrean, dan scheduler dalam satu proses dengan satu
//! `AppState` untuk pengembangan.
//!
//! - `--port P` (bind `127.0.0.1:P`) atau `--bind` (boleh diulang, seperti `karat serve`); `--assets`,
//!   `--db-max-connections` seperti `karat serve`;
//! - worker in-process: semua antrean, `--concurrency` (bawaan 1), `--grace` detik menunggu job berjalan saat
//!   SIGINT/SIGTERM (bawaan 30); scheduler in-process dengan tick `scheduler_tick_interval` (lease pemimpin seperti
//!   `karat schedule`, jadi `karat schedule` lain untuk site yang sama menjadi cadangan);
//! - site: `--site <nama>`/`--site all`, tanpa `--site` semua site direktori sites; baris log pertama memuat daftar
//!   site; menolak `db_name` `karat_dev`/`karat_difftest`/`karat_citest` kecuali `ALLOW_KARAT_DEV=1`;
//! - butuh `KARAT_JOBS_BACKEND=redis`.
//!
//! Satu sinyal berhenti mematikan ketiganya: HTTP berhenti menerima koneksi dan menunggu request berjalan (NFR-3),
//! worker berhenti mengambil job dan menunggu job berjalan sampai `--grace`, scheduler melepas lease.

use crate::schedule::{check_sites, engine, require_redis, scheduler_tick, served_sites};
use crate::{CliError, GlobalOpts};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use karat_http::jobs_bridge::JobErrorLog;
use karat_http::{AppConfig, AppState};
use karat_jobs::scheduler::{Scheduler, lease_ms};
use karat_jobs::worker::WorkerOptions;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

#[derive(clap::Args, Debug, Clone)]
pub struct DevArgs {
    /// Port HTTP di 127.0.0.1 (bawaan 8021); diabaikan bila `--bind` diberikan.
    #[arg(long, default_value_t = 8021)]
    pub port: u16,
    /// Alamat bind, boleh diulang atau dipisah koma (menggantikan `--port`).
    #[arg(long = "bind", value_delimiter = ',')]
    pub bind: Vec<SocketAddr>,
    /// Direktori aset Desk hasil bench build.
    #[arg(long, env = "KARAT_ASSETS", default_value = "var/assets")]
    pub assets: PathBuf,
    /// Ukuran pool MariaDB per site (web + worker + scheduler).
    #[arg(
        long = "db-max-connections",
        env = "KARAT_DB_MAX_CONNECTIONS",
        value_name = "N",
        default_value_t = karat_db::DEFAULT_MAX_CONNECTIONS,
        value_parser = crate::serve::parse_pool_size
    )]
    pub db_max_connections: u32,
    /// Job worker yang dijalankan serentak.
    #[arg(long, default_value_t = 1)]
    pub concurrency: usize,
    /// Detik menunggu job berjalan saat berhenti.
    #[arg(long, default_value_t = 30)]
    pub grace: u64,
}

impl DevArgs {
    /// Alamat bind efektif.
    pub fn addrs(&self) -> Vec<SocketAddr> {
        if self.bind.is_empty() {
            vec![SocketAddr::from(([127, 0, 0, 1], self.port))]
        } else {
            self.bind.clone()
        }
    }
}

/// Penulis Error Log job (`karat-doc`, sama dengan `karat worker`).
struct DocErrorLog;

impl JobErrorLog for DocErrorLog {
    fn log_error<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        title: &'a str,
        err: &'a FrappeError,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(karat_doc::error_log::log_error(ctx, title, err))
    }
}

/// Menunggu sinyal berhenti lalu memberi tahu semua komponen lewat `tx`.
#[cfg(unix)]
fn spawn_signal(tx: watch::Sender<bool>) -> std::io::Result<()> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut int = signal(SignalKind::interrupt())?;
    let mut term = signal(SignalKind::terminate())?;
    tokio::spawn(async move {
        tokio::select! {
            _ = int.recv() => {}
            _ = term.recv() => {}
        }
        tracing::info!("sinyal berhenti diterima, karat dev berhenti (web, worker, scheduler)");
        let _ = tx.send(true);
    });
    Ok(())
}

#[cfg(not(unix))]
fn spawn_signal(tx: watch::Sender<bool>) -> std::io::Result<()> {
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            tracing::info!("sinyal berhenti diterima, karat dev berhenti (web, worker, scheduler)");
        }
        let _ = tx.send(true);
    });
    Ok(())
}

/// Future yang selesai saat `rx` menerima tanda berhenti.
async fn stopped(mut rx: watch::Receiver<bool>) {
    while !*rx.borrow() {
        if rx.changed().await.is_err() {
            break;
        }
    }
}

/// `karat dev`.
pub async fn dev(opts: &GlobalOpts, args: DevArgs) -> anyhow::Result<()> {
    require_redis("karat dev")?;
    let site_names = served_sites(opts)?;
    let tick = scheduler_tick(opts)?;
    tracing::info!(
        sites = ?site_names,
        tick,
        lease_ms = lease_ms(tick),
        bind = ?args.addrs(),
        concurrency = args.concurrency,
        grace = args.grace,
        pid = std::process::id(),
        "karat dev mulai (web, worker, scheduler)"
    );
    if site_names.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    if opts.apps.is_dir() && args.assets.is_dir() {
        karat_desk::www::env::build(
            karat_core::AppFiles::new(opts.apps.clone()),
            args.assets.clone(),
            &karat_sdk::hooks::KNOWN_APPS.map(str::to_owned),
        )
        .map_err(|e| anyhow::anyhow!("template www tidak valid: {e}"))?;
    }
    let registry = crate::composed_registry(opts)?;
    let mut listeners = Vec::new();
    for addr in args.addrs() {
        let l = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|e| anyhow::anyhow!("bind {addr}: {e}"))?;
        listeners.push(l);
    }
    let server_name = listeners
        .first()
        .and_then(|l| l.local_addr().ok())
        .map_or_else(|| "127.0.0.1".to_owned(), |a| a.ip().to_string());
    let config = AppConfig {
        sites: opts.sites.clone(),
        assets: args.assets.clone(),
        apps: opts.apps.clone(),
        server_name,
        db_max_connections: args.db_max_connections,
        ..AppConfig::default()
    };
    let state = AppState::new(config, registry).map_err(CliError::from_registry)?;
    check_sites(&state, &site_names, "karat dev").await?;

    let (tx, rx) = watch::channel(false);
    spawn_signal(tx)?;

    // Worker in-process.
    let mut wopts = WorkerOptions::new(Vec::new()).map_err(CliError::Frappe)?;
    wopts.concurrency = args.concurrency.max(1);
    wopts.grace = Duration::from_secs(args.grace);
    tracing::info!(worker = %wopts.name, "worker karat dev mulai");
    let worker = tokio::spawn(karat_jobs::worker::run(
        state.clone(),
        site_names.clone(),
        wopts,
        Arc::new(DocErrorLog),
        stopped(rx.clone()),
    ));

    // Scheduler in-process.
    let eng = engine(&state, tick)?;
    tracing::info!(target: "scheduler", token = %eng.token, tick, "scheduler karat dev mulai");
    let scheduler = tokio::spawn(
        Scheduler::new(state.clone(), site_names.clone(), eng).run(stopped(rx.clone())),
    );

    // Web + realtime (seperti `karat serve`).
    for l in &listeners {
        if let Ok(addr) = l.local_addr() {
            tracing::info!(%addr, "karat dev");
        }
    }
    let realtime = karat_realtime::Realtime::new(karat_realtime::RealtimeConfig::default())?;
    realtime.start_bridge(&state);
    let router = karat_http::app(state, vec![karat_desk::routes(), realtime.routes()]);
    let web_stop = stopped(rx);
    let shutdown = async move {
        web_stop.await;
        realtime.close().await;
    };
    let web = karat_http::serve(listeners, router, shutdown).await;

    let w = worker.await;
    let s = scheduler.await;
    web?;
    match w {
        Ok(Ok(stats)) => tracing::info!(
            finished = stats.finished,
            failed = stats.failed,
            lost = stats.lost,
            "worker karat dev berhenti"
        ),
        Ok(Err(e)) => return Err(CliError::CommandFailed(e.to_string()).into()),
        Err(e) => return Err(anyhow::anyhow!("worker karat dev: {e}")),
    }
    match s {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err(CliError::CommandFailed(e.to_string()).into()),
        Err(e) => return Err(anyhow::anyhow!("scheduler karat dev: {e}")),
    }
    tracing::info!("karat dev berhenti");
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{Cli, Command};
    use clap::Parser;

    fn parse(args: &[&str]) -> DevArgs {
        match Cli::try_parse_from(args) {
            Ok(Cli {
                command: Command::Dev(a),
                ..
            }) => a,
            Ok(other) => panic!("{other:?}"),
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn argumen_dev() {
        let a = parse(&["karat", "dev", "--port", "19320", "--grace", "5"]);
        assert_eq!(
            a.addrs(),
            ["127.0.0.1:19320".parse::<SocketAddr>().unwrap()]
        );
        assert_eq!((a.grace, a.concurrency), (5, 1));
        let a = parse(&["karat", "dev", "--bind", "127.0.0.1:1,[::1]:2"]);
        assert_eq!(a.addrs().len(), 2);
    }

    #[tokio::test]
    async fn stopped_selesai_sesudah_tanda() {
        let (tx, rx) = watch::channel(false);
        let f = tokio::spawn(stopped(rx));
        tx.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(2), f)
            .await
            .unwrap()
            .unwrap();
    }
}
