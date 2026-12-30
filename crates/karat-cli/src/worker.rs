//! `karat worker` (part of FR-CLI-1 through U7, FR-JOB-2, M5-D9 c and f; stage S10): the equivalent of `bench worker`
//! (`frappe/commands/scheduler.py:start_worker` -> `utils/background_jobs.py:start_worker`) on top of the Redis queue
//! `karat_jobs::queue` and the at-least-once worker `karat_jobs::worker` (DEV-47).
//!
//! - `--queue short,default,long` (separated by commas, order = priority; default all queues in the order of
//!   `get_queues_timeout`), other names are rejected by `validate_queue` ("Queue should be one of ...");
//! - `--concurrency N` (default 1, equivalent to one RQ worker), `--burst` (exit when the queues are empty), `--grace`
//!   seconds to wait for running jobs on SIGINT/SIGTERM (default 30);
//! - sites: `--site <name>` or `--site all`; without `--site` all sites in the sites directory (upstream all sites of a
//!   bench share the RQ queues, so `bench worker` serves them all). The first log line lists the sites;
//! - refuses sites with `db_name` `karat_dev`, `karat_difftest`, or `karat_citest` unless `ALLOW_KARAT_DEV=1`
//!   (CI harness; the pattern of `restore_karat_db`, M5-D9 f);
//! - needs the Redis queue (`KARAT_JOBS_BACKEND=redis`, the default; the Inline queue runs jobs in the request process,
//!   DEV-29);
//! - MariaDB pool per site `--db-max-connections` (env `KARAT_DB_MAX_CONNECTIONS`), default `concurrency + 2` (job
//!   `Ctx`, `Ctx` of the after-commit runner, Error Log of the reaper; the `CLI_DB_MAX_CONNECTIONS` of 2 of SiteRunner
//!   is not enough for a concurrency > 1, review G1 C12);
//! - job errors are written to the Error Log through `karat_doc::error_log::log_error`
//!   (`frappe.log_error(title=method_name)`, `background_job` metadata of the S9 Error Log writer, DEV-37).

use crate::schedule::{check_sites, refused_dbs};
use crate::{CliError, GlobalOpts, sites};
use karat_core::jobs::{QueueName, validate_queue};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use karat_http::AppState;
use karat_http::jobs_bridge::JobErrorLog;
use karat_jobs::JobsBackend;
use karat_jobs::worker::WorkerOptions;
use std::sync::Arc;
use std::time::Duration;

/// CI harness DBs that are refused without `ALLOW_KARAT_DEV=1` (M5-D9 f).
pub const PROTECTED_DBS: [&str; 3] = ["karat_dev", "karat_difftest", "karat_citest"];

#[derive(clap::Args, Debug, Clone)]
pub struct WorkerArgs {
    /// Queues separated by commas, order = priority (`bench worker --queue`); default `short,default,long`.
    #[arg(long, value_delimiter = ',')]
    pub queue: Vec<String>,
    /// Number of jobs to run concurrently (default 1).
    #[arg(long, default_value_t = 1)]
    pub concurrency: usize,
    /// Exit when all queues are empty (`bench worker --burst`).
    #[arg(long)]
    pub burst: bool,
    /// Seconds to wait for running jobs when stopping.
    #[arg(long, default_value_t = 30)]
    pub grace: u64,
    /// MariaDB pool size per site; default `concurrency + 2`.
    #[arg(
        long = "db-max-connections",
        env = "KARAT_DB_MAX_CONNECTIONS",
        value_name = "N",
        value_parser = crate::serve::parse_pool_size
    )]
    pub db_max_connections: Option<u32>,
}

/// Error Log writer for jobs (`karat-doc`).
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

/// Queue names of `--queue` (empty = all).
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

/// Sites to serve: `--site` (a name or `all`), otherwise all sites in the sites directory.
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
        tracing::info!("stop signal received, worker waits for running jobs");
    })
}

#[cfg(not(unix))]
fn shutdown_signal() -> std::io::Result<impl std::future::Future<Output = ()> + Send + 'static> {
    Ok(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            tracing::info!("stop signal received, worker waits for running jobs");
        }
    })
}

/// `karat worker`.
pub async fn worker(opts: &GlobalOpts, args: WorkerArgs) -> anyhow::Result<()> {
    if JobsBackend::from_env()? != JobsBackend::Redis {
        return Err(CliError::CommandFailed(
            "karat worker needs KARAT_JOBS_BACKEND=redis (the inline queue runs jobs in the request process)".into(),
        )
        .into());
    }
    let queues = parse_queues(&args.queue)?;
    let site_names = worker_sites(opts)?;
    let mut wopts = WorkerOptions::new(queues).map_err(CliError::Frappe)?;
    wopts.concurrency = args.concurrency.max(1);
    wopts.burst = args.burst;
    wopts.grace = Duration::from_secs(args.grace);
    wopts.refused_dbs = refused_dbs();
    tracing::info!(
        sites = ?site_names,
        queues = %wopts.queues.iter().map(|q| q.as_str()).collect::<Vec<_>>().join(","),
        worker = %wopts.name,
        concurrency = wopts.concurrency,
        burst = wopts.burst,
        "karat worker started"
    );
    if site_names.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    let pool = args
        .db_max_connections
        .unwrap_or_else(|| u32::try_from(wopts.concurrency + 2).unwrap_or(u32::MAX));
    let registry = crate::composed_registry(opts)?;
    let config = crate::app_config::app_config(opts, pool);
    let state = AppState::new(config, registry).map_err(CliError::from_registry)?;
    check_sites(&state, &site_names, "worker").await?;
    let signal = shutdown_signal()?;
    let stats =
        karat_jobs::worker::run(state, site_names, wopts, Arc::new(DocErrorLog), signal).await?;
    tracing::info!(
        finished = stats.finished,
        failed = stats.failed,
        lost = stats.lost,
        requeued = stats.requeued,
        abandoned = stats.abandoned,
        "karat worker stopped"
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
    fn worker_arguments() {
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
