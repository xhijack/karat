//! `karat schedule` (FR-JOB-3, FR-CLI-1 through U7, M5-D9 d and f): the equivalent of `bench schedule`
//! (`frappe/commands/scheduler.py:start_scheduler` -> `utils/scheduler.py:start_scheduler`) on top of
//! [`karat_jobs::scheduler`].
//!
//! - the tick `scheduler_tick_interval` of `common_site_config.json` (default 240, aligned to 4 minutes UTC);
//! - sites: `--site <name>`/`--site all`, without `--site` all sites in the sites directory
//!   (`enqueue_events_for_all_sites`); the first log line lists the sites, tick, L, and lease token;
//! - a second process stays alive as the standby through the Redis leader lease (DEV-53; upstream exits at once);
//! - refuses sites with `db_name` `karat_dev`, `karat_difftest`, or `karat_citest` unless `ALLOW_KARAT_DEV=1`
//!   (M5-D9 f, the pattern of `karat worker`);
//! - needs the Redis queue (`KARAT_JOBS_BACKEND=redis`, the default); SIGINT/SIGTERM stops the tick and releases the
//!   lease.

use crate::worker::PROTECTED_DBS;
use crate::{CliError, GlobalOpts, sites};
use karat_http::AppState;
use karat_jobs::JobsBackend;
use karat_jobs::scheduler::{Engine, Scheduler, Shuffler, get_scheduler_tick, lease_ms, new_token};

/// MariaDB pool size per site of `karat schedule`: one read connection per tick (without a job `Ctx`).
pub const SCHEDULE_DB_MAX_CONNECTIONS: u32 = 2;

#[derive(clap::Args, Debug, Clone)]
pub struct ScheduleArgs {
    /// MariaDB pool size per site; default 2.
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

/// Sites to serve: `--site` (a name or `all`), otherwise all sites in the sites directory.
pub(crate) fn served_sites(opts: &GlobalOpts) -> Result<Vec<String>, CliError> {
    if opts.site.as_deref().is_some_and(|s| !s.is_empty()) {
        sites::get_sites(opts)
    } else {
        sites::all_sites(&opts.sites)
    }
}

/// CI harness DBs that the worker and scheduler do not serve; empty with `ALLOW_KARAT_DEV=1`.
pub(crate) fn refused_dbs() -> &'static [&'static str] {
    if allow_karat_dev() {
        &[]
    } else {
        &PROTECTED_DBS
    }
}

/// Checks `names` before the start: every site must exist and its `db_name` must not be in [`refused_dbs`]. A site that
/// cannot be opened yet (corrupt `site_config.json`, no `db_name`, or one that asks for TLS to MariaDB, S-MISC-07) is
/// logged as an error. The worker and scheduler keep trying until it opens, while the other sites run, like
/// `scheduler.py:enqueue_events_for_all_sites`, which catches errors per site. If none of them can be opened,
/// the first error is returned.
pub(crate) async fn check_sites(
    state: &AppState,
    names: &[String],
    what: &str,
) -> Result<(), CliError> {
    let mut readable = false;
    let mut first = None;
    for name in names {
        if !state.sites.exists(name) {
            return Err(CliError::IncorrectSitePath(name.clone()));
        }
        let site = match state.sites.get(name).await {
            Ok(site) => site,
            Err(e) => {
                tracing::error!(site = %name, error = %e, "{what} cannot open the site yet; retrying until it can");
                first.get_or_insert(CliError::Db(format!("site {name}: {e}")));
                continue;
            }
        };
        let db = site.cache.db_name();
        if refused_dbs().contains(&db) {
            return Err(CliError::CommandFailed(format!(
                "refusing to run {what} for site {name} (db_name {db}, a CI harness DB); ALLOW_KARAT_DEV=1 to force it"
            )));
        }
        readable = true;
    }
    match first {
        Some(e) if !readable => Err(e),
        _ => Ok(()),
    }
}

/// Needs the Redis queue (`KARAT_JOBS_BACKEND=redis`).
pub(crate) fn require_redis(what: &str) -> Result<(), CliError> {
    if JobsBackend::from_env()? != JobsBackend::Redis {
        return Err(CliError::CommandFailed(format!(
            "{what} needs KARAT_JOBS_BACKEND=redis (the inline queue runs jobs in the request process)"
        )));
    }
    Ok(())
}

/// The scheduler tick from `common_site_config.json`.
pub(crate) fn scheduler_tick(opts: &GlobalOpts) -> Result<u64, CliError> {
    let common = karat_core::config::common_site_config(&opts.sites)?;
    get_scheduler_tick(&common).map_err(|e| CliError::CommandFailed(e.to_string()))
}

/// The [`Engine`] of this process (a new lease token, a randomly seeded shuffler).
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
        tracing::info!(target: "scheduler", "stop signal received, scheduler stopped");
    })
}

#[cfg(not(unix))]
fn shutdown_signal() -> std::io::Result<impl std::future::Future<Output = ()> + Send + 'static> {
    Ok(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            tracing::info!(target: "scheduler", "stop signal received, scheduler stopped");
        }
    })
}

/// `karat schedule`.
pub async fn schedule(opts: &GlobalOpts, args: ScheduleArgs) -> anyhow::Result<()> {
    require_redis("karat schedule")?;
    let site_names = served_sites(opts)?;
    let tick = scheduler_tick(opts)?;
    let registry = crate::composed_registry(opts)?;
    let config = crate::app_config::app_config(
        opts,
        args.db_max_connections
            .unwrap_or(SCHEDULE_DB_MAX_CONNECTIONS),
    );
    let state = AppState::new(config, registry).map_err(CliError::from_registry)?;
    let engine = engine(&state, tick)?;
    tracing::info!(
        target: "scheduler",
        sites = ?site_names,
        tick,
        lease_ms = lease_ms(tick),
        token = %engine.token,
        pid = std::process::id(),
        "karat schedule started"
    );
    if site_names.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    check_sites(&state, &site_names, "scheduler").await?;
    let signal = shutdown_signal()?;
    Scheduler::new(state, site_names, engine)
        .refusing(refused_dbs())
        .run(signal)
        .await
        .map_err(|e| CliError::CommandFailed(e.to_string()))?;
    Ok(())
}

/// The [`karat_desk::deferred_insert::RawCache`] bridge on top of the `karat-jobs` Redis client (`LPOP`, `SISMEMBER` on
/// the site's `redis_cache`), installed by [`crate::registry`].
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
    use crate::{Cli, CliError, Command, GlobalOpts};
    use clap::Parser;
    use karat_jobs::manifest::{MANIFEST, Status};
    use std::collections::BTreeSet;

    #[test]
    fn schedule_arguments() {
        match Cli::try_parse_from(["karat", "schedule", "--db-max-connections", "3"]) {
            Ok(Cli {
                command: Command::Schedule(a),
                ..
            }) => assert_eq!(a.db_max_connections, Some(3)),
            other => panic!("{other:?}"),
        }
    }

    /// A site that cannot be opened does not stop the other sites; if there is no other site, the error names the site.
    #[tokio::test]
    async fn tls_site_is_skipped() {
        let dir = std::env::temp_dir().join(format!("karat-cli-site-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (site, config) in [
            ("a.localhost", r#"{"db_name": "_a"}"#),
            ("b.localhost", r#"{"db_name": "_b", "db_ssl_ca": "/x.pem"}"#),
            ("c.localhost", r#"{"db_name": "_c"}"#),
            ("d.localhost", r#"{"db_name": "_d""#),
            ("e.localhost", r#"{"db_nama": "_e"}"#),
        ] {
            std::fs::create_dir_all(dir.join(site)).unwrap();
            std::fs::write(dir.join(site).join("site_config.json"), config).unwrap();
        }
        let common =
            r#"{"redis_cache": "redis://127.0.0.1:1", "redis_queue": "redis://127.0.0.1:1"}"#;
        std::fs::write(dir.join("common_site_config.json"), common).unwrap();
        let opts = GlobalOpts {
            site: None,
            sites: dir.clone(),
            apps: "/tidak/ada".into(),
            assets: "/tidak/ada".into(),
            verbose: false,
            force: false,
        };
        let runner = crate::sites::SiteRunner::new(&opts).await.unwrap();
        let names = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let all = names(&[
            "a.localhost",
            "b.localhost",
            "c.localhost",
            "d.localhost",
            "e.localhost",
        ]);
        super::check_sites(runner.state(), &all, "uji")
            .await
            .unwrap();
        for (site, error) in [
            ("b.localhost", "site b.localhost: db_ssl_ca is set"),
            ("d.localhost", "site d.localhost: "),
            ("e.localhost", "site e.localhost: "),
        ] {
            let e = super::check_sites(runner.state(), &names(&[site]), "uji")
                .await
                .unwrap_err();
            assert!(e.to_string().starts_with(error), "{e}");
        }
        // A mistyped name is not skipped silently.
        let typo = names(&["a.localhost", "tidak-ada.localhost"]);
        let e = super::check_sites(runner.state(), &typo, "uji").await;
        assert!(matches!(e, Err(CliError::IncorrectSitePath(_))), "{e:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The scheduler manifest (karat-jobs) matches the `scheduler_events` of the frappe hooks (karat-sdk, port of
    /// `hooks.py`): every hook method is in the manifest and vice versa.
    #[test]
    fn manifest_matches_hooks_scheduler_events() {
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

    /// Composition registry: Ported/NoOpGuarded methods have a real handler, Unported/Permanent ones a D-4 handler
    /// (`register_unported`), without duplicate registrations.
    #[test]
    fn registry_has_handler_for_every_manifest_method() {
        let mut reg = crate::registry();
        let errors = reg.take_errors();
        assert!(errors.is_empty(), "{errors:?}");
        for e in MANIFEST {
            assert!(
                reg.get_job(e.method).is_some(),
                "{} ({:?}) without a handler",
                e.method,
                e.status
            );
        }
        assert!(MANIFEST.iter().any(|e| e.status == Status::Ported));
    }
}
