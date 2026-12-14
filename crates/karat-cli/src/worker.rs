//! `karat worker` (FR-CLI-1 sebagian lewat U7, FR-JOB-2, M5-D9 c dan f; tahap S10): padanan `bench worker`
//! (`frappe/commands/scheduler.py:start_worker` -> `utils/background_jobs.py:start_worker`) di atas antrean Redis
//! `karat_jobs::queue` dan worker at-least-once `karat_jobs::worker` (DEV-47).
//!
//! - `--queue short,default,long` (dipisah koma, urutan = prioritas; bawaan semua antrean urutan
//!   `get_queues_timeout`), nama di luar itu ditolak `validate_queue` ("Queue should be one of ...");
//! - `--concurrency N` (bawaan 1, setara satu worker RQ), `--burst` (keluar saat antrean kosong), `--grace` detik
//!   menunggu job berjalan saat SIGINT/SIGTERM (bawaan 30);
//! - site: `--site <nama>` atau `--site all`; tanpa `--site` semua site direktori sites (antrean RQ upstream dibagi
//!   semua site bench, jadi `bench worker` melayani semuanya). Baris log pertama memuat daftar site;
//! - menolak site ber-`db_name` `karat_dev`, `karat_difftest`, atau `karat_citest` kecuali `ALLOW_KARAT_DEV=1`
//!   (harness CI; pola `restore_karat_db`, M5-D9 f);
//! - butuh `KARAT_JOBS_BACKEND=redis` (antrean Inline menjalankan job di proses request, DEV-29);
//! - pool MariaDB per site `--db-max-connections` (env `KARAT_DB_MAX_CONNECTIONS`), bawaan `concurrency + 2`
//!   (`Ctx` job, `Ctx` runner after-commit, Error Log reaper; `CLI_DB_MAX_CONNECTIONS` 2 SiteRunner tidak cukup
//!   untuk konkurensi > 1, review G1 C12);
//! - galat job ditulis ke Error Log lewat `karat_doc::error_log::log_error` (`frappe.log_error(title=method_name)`,
//!   metadata `background_job` milik penulis Error Log S9, DEV-37).

use crate::{CliError, GlobalOpts, sites};
use karat_core::jobs::{QueueName, validate_queue};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use karat_http::jobs_bridge::JobErrorLog;
use karat_http::{AppConfig, AppState};
use karat_jobs::JobsBackend;
use karat_jobs::worker::WorkerOptions;
use std::sync::Arc;
use std::time::Duration;

/// DB harness CI yang ditolak tanpa `ALLOW_KARAT_DEV=1` (M5-D9 f).
pub const PROTECTED_DBS: [&str; 3] = ["karat_dev", "karat_difftest", "karat_citest"];

#[derive(clap::Args, Debug, Clone)]
pub struct WorkerArgs {
    /// Antrean dipisah koma, urutan = prioritas (`bench worker --queue`); bawaan `short,default,long`.
    #[arg(long, value_delimiter = ',')]
    pub queue: Vec<String>,
    /// Job yang dijalankan serentak (bawaan 1).
    #[arg(long, default_value_t = 1)]
    pub concurrency: usize,
    /// Keluar saat semua antrean kosong (`bench worker --burst`).
    #[arg(long)]
    pub burst: bool,
    /// Detik menunggu job berjalan saat berhenti.
    #[arg(long, default_value_t = 30)]
    pub grace: u64,
    /// Ukuran pool MariaDB per site; bawaan `concurrency + 2`.
    #[arg(
        long = "db-max-connections",
        env = "KARAT_DB_MAX_CONNECTIONS",
        value_name = "N",
        value_parser = crate::serve::parse_pool_size
    )]
    pub db_max_connections: Option<u32>,
}

/// Penulis Error Log job (`karat-doc`).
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

/// Nama antrean `--queue` (kosong = semua).
pub fn parse_queues(names: &[String]) -> Result<Vec<QueueName>, CliError> {
    let mut out = Vec::new();
    for n in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
        let q = validate_queue(n).map_err(|e| CliError::CommandFailed(e.message))?;
        if !out.contains(&q) {
            out.push(q);
        }
    }
    Ok(out)
}

/// `ALLOW_KARAT_DEV=1`.
fn allow_karat_dev() -> bool {
    std::env::var("ALLOW_KARAT_DEV").is_ok_and(|v| v == "1")
}

/// Site yang dilayani: `--site` (nama atau `all`), selain itu semua site direktori sites.
fn worker_sites(opts: &GlobalOpts) -> Result<Vec<String>, CliError> {
    if opts.site.as_deref().is_some_and(|s| !s.is_empty()) {
        sites::get_sites(opts)
    } else {
        sites::all_sites(&opts.sites)
    }
}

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
        tracing::info!("sinyal berhenti diterima, worker menunggu job berjalan");
    })
}

#[cfg(not(unix))]
fn shutdown_signal() -> std::io::Result<impl std::future::Future<Output = ()> + Send + 'static> {
    Ok(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            tracing::info!("sinyal berhenti diterima, worker menunggu job berjalan");
        }
    })
}

/// `karat worker`.
pub async fn worker(opts: &GlobalOpts, args: WorkerArgs) -> anyhow::Result<()> {
    if JobsBackend::from_env()? != JobsBackend::Redis {
        return Err(CliError::CommandFailed(
            "karat worker butuh KARAT_JOBS_BACKEND=redis (antrean inline menjalankan job di proses request)".into(),
        )
        .into());
    }
    let queues = parse_queues(&args.queue)?;
    let site_names = worker_sites(opts)?;
    let mut wopts = WorkerOptions::new(queues).map_err(CliError::Frappe)?;
    wopts.concurrency = args.concurrency.max(1);
    wopts.burst = args.burst;
    wopts.grace = Duration::from_secs(args.grace);
    tracing::info!(
        sites = ?site_names,
        queues = %wopts.queues.iter().map(|q| q.as_str()).collect::<Vec<_>>().join(","),
        worker = %wopts.name,
        concurrency = wopts.concurrency,
        burst = wopts.burst,
        "karat worker mulai"
    );
    if site_names.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    let pool = args
        .db_max_connections
        .unwrap_or_else(|| u32::try_from(wopts.concurrency + 2).unwrap_or(u32::MAX));
    let registry = crate::composed_registry(opts)?;
    let config = AppConfig {
        sites: opts.sites.clone(),
        apps: opts.apps.clone(),
        db_max_connections: pool,
        ..AppConfig::default()
    };
    let state = AppState::new(config, registry).map_err(CliError::from_registry)?;
    for name in &site_names {
        if !state.sites.exists(name) {
            return Err(CliError::IncorrectSitePath(name.clone()).into());
        }
        let site = state
            .sites
            .get(name)
            .await
            .map_err(|e| CliError::Db(e.to_string()))?;
        let db = site.cache.db_name();
        if PROTECTED_DBS.contains(&db) && !allow_karat_dev() {
            return Err(CliError::CommandFailed(format!(
                "menolak menjalankan worker untuk site {name} (db_name {db}, DB harness CI); ALLOW_KARAT_DEV=1 untuk memaksa"
            ))
            .into());
        }
    }
    let signal = shutdown_signal()?;
    let stats =
        karat_jobs::worker::run(state, site_names, wopts, Arc::new(DocErrorLog), signal).await?;
    tracing::info!(
        finished = stats.finished,
        failed = stats.failed,
        lost = stats.lost,
        requeued = stats.requeued,
        abandoned = stats.abandoned,
        "karat worker berhenti"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{Cli, Command};
    use clap::Parser;

    fn parse(args: &[&str]) -> WorkerArgs {
        match Cli::try_parse_from(args) {
            Ok(Cli {
                command: Command::Worker(a),
                ..
            }) => a,
            Ok(other) => panic!("{other:?}"),
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn argumen_worker() {
        let a = parse(&["karat", "worker"]);
        assert!(a.queue.is_empty() && !a.burst);
        assert_eq!((a.concurrency, a.grace), (1, 30));
        let a = parse(&[
            "karat",
            "worker",
            "--queue",
            "long,short",
            "--burst",
            "--concurrency",
            "2",
        ]);
        assert_eq!(
            parse_queues(&a.queue).unwrap(),
            [QueueName::Long, QueueName::Short]
        );
        assert!(a.burst);
        assert_eq!(a.concurrency, 2);
        assert!(parse_queues(&[]).unwrap().is_empty());
        let e = parse_queues(&["high".into()]).unwrap_err();
        assert_eq!(e.to_string(), "Queue should be one of short, default, long");
        assert_eq!(e.exit_code(), 2);
    }
}
