//! `karat schedule` (FR-JOB-3, FR-CLI-1 lewat U7, M5-D9 d dan f): padanan `bench schedule`
//! (`frappe/commands/scheduler.py:start_scheduler` -> `utils/scheduler.py:start_scheduler`) di atas
//! [`karat_jobs::scheduler`].
//!
//! - tick `scheduler_tick_interval` `common_site_config.json` (bawaan 240, dirata 4 menit UTC);
//! - site: `--site <nama>`/`--site all`, tanpa `--site` semua site direktori sites (`enqueue_events_for_all_sites`);
//!   baris log pertama memuat daftar site, tick, L, dan token lease;
//! - proses kedua hidup sebagai cadangan dengan lease pemimpin Redis (DEV-53; upstream keluar segera);
//! - menolak site ber-`db_name` `karat_dev`, `karat_difftest`, atau `karat_citest` kecuali `ALLOW_KARAT_DEV=1`
//!   (M5-D9 f, pola `karat worker`);
//! - butuh `KARAT_JOBS_BACKEND=redis`; SIGINT/SIGTERM menghentikan tick dan melepas lease.

use crate::worker::PROTECTED_DBS;
use crate::{CliError, GlobalOpts, sites};
use karat_http::{AppConfig, AppState};
use karat_jobs::JobsBackend;
use karat_jobs::scheduler::{Engine, Scheduler, Shuffler, get_scheduler_tick, lease_ms, new_token};

/// Ukuran pool MariaDB per site `karat schedule`: satu koneksi baca per tick (tanpa `Ctx` job).
pub const SCHEDULE_DB_MAX_CONNECTIONS: u32 = 2;

#[derive(clap::Args, Debug, Clone)]
pub struct ScheduleArgs {
    /// Ukuran pool MariaDB per site; bawaan 2.
    #[arg(
        long = "db-max-connections",
        env = "KARAT_DB_MAX_CONNECTIONS",
        value_name = "N",
        value_parser = crate::serve::parse_pool_size
    )]
    pub db_max_connections: Option<u32>,
}

/// `ALLOW_KARAT_DEV=1`.
pub(crate) fn allow_karat_dev() -> bool {
    std::env::var("ALLOW_KARAT_DEV").is_ok_and(|v| v == "1")
}

/// Site yang dilayani: `--site` (nama atau `all`), selain itu semua site direktori sites.
pub(crate) fn served_sites(opts: &GlobalOpts) -> Result<Vec<String>, CliError> {
    if opts.site.as_deref().is_some_and(|s| !s.is_empty()) {
        sites::get_sites(opts)
    } else {
        sites::all_sites(&opts.sites)
    }
}

/// Site harus ada dan `db_name`-nya bukan DB harness CI (kecuali `ALLOW_KARAT_DEV=1`).
pub(crate) async fn check_sites(
    state: &AppState,
    names: &[String],
    what: &str,
) -> Result<(), CliError> {
    for name in names {
        if !state.sites.exists(name) {
            return Err(CliError::IncorrectSitePath(name.clone()));
        }
        let site = state
            .sites
            .get(name)
            .await
            .map_err(|e| CliError::Db(e.to_string()))?;
        let db = site.cache.db_name();
        if PROTECTED_DBS.contains(&db) && !allow_karat_dev() {
            return Err(CliError::CommandFailed(format!(
                "menolak menjalankan {what} untuk site {name} (db_name {db}, DB harness CI); ALLOW_KARAT_DEV=1 untuk memaksa"
            )));
        }
    }
    Ok(())
}

/// Butuh antrean Redis (`KARAT_JOBS_BACKEND=redis`).
pub(crate) fn require_redis(what: &str) -> Result<(), CliError> {
    if JobsBackend::from_env()? != JobsBackend::Redis {
        return Err(CliError::CommandFailed(format!(
            "{what} butuh KARAT_JOBS_BACKEND=redis (antrean inline menjalankan job di proses request)"
        )));
    }
    Ok(())
}

/// Tick scheduler dari `common_site_config.json`.
pub(crate) fn scheduler_tick(opts: &GlobalOpts) -> Result<u64, CliError> {
    let common = karat_core::config::common_site_config(&opts.sites)?;
    get_scheduler_tick(&common).map_err(|e| CliError::CommandFailed(e.to_string()))
}

/// [`Engine`] proses ini (token lease baru, pengacak berbenih acak).
pub(crate) fn engine(state: &AppState, tick: u64) -> Result<Engine, CliError> {
    let token = new_token().map_err(|e| CliError::CommandFailed(e.to_string()))?;
    Ok(Engine::new(
        token,
        tick,
        state.clock.clone(),
        Shuffler::from_entropy(),
    ))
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
        tracing::info!(target: "scheduler", "sinyal berhenti diterima, scheduler berhenti");
    })
}

#[cfg(not(unix))]
fn shutdown_signal() -> std::io::Result<impl std::future::Future<Output = ()> + Send + 'static> {
    Ok(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            tracing::info!(target: "scheduler", "sinyal berhenti diterima, scheduler berhenti");
        }
    })
}

/// `karat schedule`.
pub async fn schedule(opts: &GlobalOpts, args: ScheduleArgs) -> anyhow::Result<()> {
    require_redis("karat schedule")?;
    let site_names = served_sites(opts)?;
    let tick = scheduler_tick(opts)?;
    let registry = crate::composed_registry(opts)?;
    let config = AppConfig {
        sites: opts.sites.clone(),
        apps: opts.apps.clone(),
        db_max_connections: args
            .db_max_connections
            .unwrap_or(SCHEDULE_DB_MAX_CONNECTIONS),
        ..AppConfig::default()
    };
    let state = AppState::new(config, registry).map_err(CliError::from_registry)?;
    let engine = engine(&state, tick)?;
    tracing::info!(
        target: "scheduler",
        sites = ?site_names,
        tick,
        lease_ms = lease_ms(tick),
        token = %engine.token,
        pid = std::process::id(),
        "karat schedule mulai"
    );
    if site_names.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    check_sites(&state, &site_names, "scheduler").await?;
    let signal = shutdown_signal()?;
    Scheduler::new(state, site_names, engine)
        .run(signal)
        .await
        .map_err(|e| CliError::CommandFailed(e.to_string()))?;
    Ok(())
}

/// Jembatan [`karat_desk::deferred_insert::RawCache`] di atas klien Redis `karat-jobs` (`LPOP`, `SISMEMBER` atas
/// `redis_cache` site), dipasang [`crate::registry`].
#[derive(Debug, Clone, Copy, Default)]
pub struct JobsRawCache;

impl karat_desk::deferred_insert::RawCache for JobsRawCache {
    fn lpop<'a>(
        &'a self,
        site: &'a karat_core::Site,
        key: &'a str,
    ) -> karat_core::BoxFuture<'a, karat_core::FrappeResult<Option<String>>> {
        Box::pin(karat_jobs::manifest::cache_lpop(site, key))
    }

    fn sismember<'a>(
        &'a self,
        site: &'a karat_core::Site,
        key: &'a str,
        member: &'a str,
    ) -> karat_core::BoxFuture<'a, karat_core::FrappeResult<bool>> {
        Box::pin(karat_jobs::manifest::cache_sismember(site, key, member))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::{Cli, Command};
    use clap::Parser;
    use karat_jobs::manifest::{MANIFEST, Status};
    use std::collections::BTreeSet;

    #[test]
    fn argumen_schedule() {
        match Cli::try_parse_from(["karat", "schedule", "--db-max-connections", "3"]) {
            Ok(Cli {
                command: Command::Schedule(a),
                ..
            }) => assert_eq!(a.db_max_connections, Some(3)),
            other => panic!("{other:?}"),
        }
    }

    /// Manifest scheduler (karat-jobs) cocok dengan `scheduler_events` hooks frappe (karat-sdk, port `hooks.py`):
    /// setiap method hooks ada di manifest dan sebaliknya.
    #[test]
    fn manifest_cocok_dengan_hooks_scheduler_events() {
        let hooks = karat_sdk::hooks::app_hooks("frappe").unwrap();
        let events = hooks.dict("scheduler_events").unwrap();
        let mut from_hooks = BTreeSet::new();
        for (kind, v) in events {
            let lists: Vec<_> = if kind == "cron" {
                v.as_object().unwrap().values().collect()
            } else {
                vec![v]
            };
            for list in lists {
                for m in list.as_array().unwrap() {
                    from_hooks.insert(m.as_str().unwrap().to_owned());
                }
            }
        }
        let from_manifest: BTreeSet<String> =
            MANIFEST.iter().map(|e| e.method.to_owned()).collect();
        assert_eq!(from_hooks, from_manifest);
    }

    /// Registri komposisi: method Ported/NoOpGuarded punya handler nyata, Unported/Permanen handler D-4
    /// (`register_unported`), tanpa pendaftaran ganda.
    #[test]
    fn registri_punya_handler_semua_method_manifest() {
        let mut reg = crate::registry();
        let errors = reg.take_errors();
        assert!(errors.is_empty(), "{errors:?}");
        for e in MANIFEST {
            assert!(
                reg.get_job(e.method).is_some(),
                "{} ({:?}) tanpa handler",
                e.method,
                e.status
            );
        }
        assert!(MANIFEST.iter().any(|e| e.status == Status::Ported));
    }
}
