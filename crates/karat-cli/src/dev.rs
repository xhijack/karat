//! `karat dev` (FR-CLI-5 `SPEC.md:392`, M5-D9 f; the equivalent of `bench start` with a Procfile of `web`, `socketio`,
//! `schedule`, `worker`): the HTTP + realtime server, the queue worker, and the scheduler in one process with one
//! `AppState`, for development.
//!
//! - `--port P` (bind `127.0.0.1:P`) or `--bind` (repeatable, like `karat serve`);
//!   `--db-max-connections` like `karat serve`;
//! - in-process worker: all queues, `--concurrency` (default 1), `--grace` seconds to wait for running jobs on
//!   SIGINT/SIGTERM (default 30); in-process scheduler with the tick `scheduler_tick_interval` (a leader lease like
//!   `karat schedule`, so another `karat schedule` for the same site becomes the standby);
//! - sites: `--site <name>`/`--site all`, without `--site` all sites in the sites directory; the first log line lists
//!   the sites; refuses the `db_name`s `karat_dev`/`karat_difftest`/`karat_citest` unless `ALLOW_KARAT_DEV=1`;
//! - needs the Redis queue (`KARAT_JOBS_BACKEND=redis`, the default).
//!
//! One stop signal shuts down all three: HTTP stops accepting connections and waits for running requests (NFR-3),
//! the worker stops taking jobs and waits for running jobs up to `--grace`, the scheduler releases its lease.

use crate::app_config::{app_config, check_sources};
use crate::schedule::{
    check_sites, engine, refused_dbs, require_redis, scheduler_tick, served_sites,
};
use crate::{CliError, GlobalOpts};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use karat_http::jobs_bridge::JobErrorLog;
use karat_http::{AppConfig, AppState};
use karat_jobs::scheduler::{Scheduler, lease_ms};
use karat_jobs::worker::WorkerOptions;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

#[derive(clap::Args, Debug, Clone)]
pub struct DevArgs {
    /// HTTP port on 127.0.0.1 (default 8021); ignored if `--bind` is given.
    #[arg(long, default_value_t = 8021)]
    pub port: u16,
    /// Bind address, repeatable or separated by commas (replaces `--port`).
    #[arg(long = "bind", value_delimiter = ',')]
    pub bind: Vec<SocketAddr>,
    /// MariaDB pool size per site (web + worker + scheduler).
    #[arg(
        long = "db-max-connections",
        env = "KARAT_DB_MAX_CONNECTIONS",
        value_name = "N",
        default_value_t = karat_db::DEFAULT_MAX_CONNECTIONS,
        value_parser = crate::serve::parse_pool_size
    )]
    pub db_max_connections: u32,
    /// Number of worker jobs to run concurrently.
    #[arg(long, default_value_t = 1)]
    pub concurrency: usize,
    /// Seconds to wait for running jobs when stopping.
    #[arg(long, default_value_t = 30)]
    pub grace: u64,
}

impl DevArgs {
    /// The effective bind addresses.
    pub fn addrs(&self) -> Vec<SocketAddr> {
        if self.bind.is_empty() {
            vec![SocketAddr::from(([127, 0, 0, 1], self.port))]
        } else {
            self.bind.clone()
        }
    }
}

/// Error Log writer for jobs (`karat-doc`, the same as `karat worker`).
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

/// Waits for a stop signal and then tells all components through `tx`.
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
        tracing::info!("stop signal received, karat dev is stopping (web, worker, scheduler)");
        let _ = tx.send(true);
    });
    Ok(())
}

#[cfg(not(unix))]
fn spawn_signal(tx: watch::Sender<bool>) -> std::io::Result<()> {
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            tracing::info!("stop signal received, karat dev is stopping (web, worker, scheduler)");
        }
        let _ = tx.send(true);
    });
    Ok(())
}

/// A future that completes when `rx` receives the stop mark.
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
        "karat dev started (web, worker, scheduler)"
    );
    if site_names.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    let config = app_config(opts, args.db_max_connections);
    check_sources(&config)?;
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
        server_name,
        ..config
    };
    let state = AppState::new(config, registry).map_err(CliError::from_registry)?;
    check_sites(&state, &site_names, "karat dev").await?;
    crate::serve::warn_missing_host_names(&opts.sites, &site_names, &listeners);

    let (tx, rx) = watch::channel(false);
    spawn_signal(tx)?;

    // Worker in-process.
    let mut wopts = WorkerOptions::new(Vec::new()).map_err(CliError::Frappe)?;
    wopts.concurrency = args.concurrency.max(1);
    wopts.grace = Duration::from_secs(args.grace);
    wopts.refused_dbs = refused_dbs();
    tracing::info!(worker = %wopts.name, "karat dev worker started");
    let worker = tokio::spawn(karat_jobs::worker::run(
        state.clone(),
        site_names.clone(),
        wopts,
        Arc::new(DocErrorLog),
        stopped(rx.clone()),
    ));

    // Scheduler in-process.
    let eng = engine(&state, tick)?;
    tracing::info!(target: "scheduler", token = %eng.token, tick, "karat dev scheduler started");
    let scheduler = tokio::spawn(
        Scheduler::new(state.clone(), site_names.clone(), eng)
            .refusing(refused_dbs())
            .run(stopped(rx.clone())),
    );

    // Web + realtime (like `karat serve`).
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
            "karat dev worker stopped"
        ),
        Ok(Err(e)) => return Err(CliError::CommandFailed(e.to_string()).into()),
        Err(e) => return Err(anyhow::anyhow!("worker karat dev: {e}")),
    }
    match s {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err(CliError::CommandFailed(e.to_string()).into()),
        Err(e) => return Err(anyhow::anyhow!("scheduler karat dev: {e}")),
    }
    tracing::info!("karat dev stopped");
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
    fn dev_arguments() {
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
    async fn stopped_completes_after_signal() {
        let (tx, rx) = watch::channel(false);
        let f = tokio::spawn(stopped(rx));
        tx.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(2), f)
            .await
            .unwrap()
            .unwrap();
    }
}
