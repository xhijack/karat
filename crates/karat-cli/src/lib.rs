//! `karat`: composition root and CLI commands (docs/m1/decisions.md, the contract between stages; M5-D15, cli C1).
//!
//! Since M5 (S5) `karat-cli` is a lib + bin: [`Cli`] (global options [`GlobalOpts`], the equivalent of
//! `bench --site <s|all> [--verbose] [--force]`, `frappe/utils/bench_helper.py:app_group`), site resolution
//! [`sites::get_sites`], a background `Ctx` per site [`sites::SiteRunner`] (used by the worker, the scheduler,
//! `karat dev`, and admin commands), and the registry composition [`registry`], which is the same for `karat serve` and
//! the other commands. The command modules of other stages (S10 worker, S20 scheduler, S21/S22 backup and admin)
//! register their subcommands in [`Command`].

pub mod admin;
pub mod app;
pub mod app_config;
pub mod apps;
pub mod backup;
pub mod db_console;
pub mod dev;
pub mod doctor;
pub mod execute;
pub mod install;
pub mod mariadb;
pub mod migrate;
pub mod newsite;
pub mod post_schema_updates;
mod render_child;
pub mod restore;
pub mod scaffold;
pub mod schedule;
pub mod scheduler_cmd;
pub mod serve;
pub mod serve_versions;
pub mod signals;
mod site_lock;
pub mod sites;
pub mod worker;

pub use sites::{SiteRunner, get_site, get_sites};

use clap::{Parser, Subcommand};
use karat_http::{Registry, RegistryError};
use std::path::PathBuf;

/// `karat [global options] <command>`. `karat --version` = the version of the Karat binary (clap); `karat version`
/// (S22) replicates `bench version` (D-CLI-5).
#[derive(Parser, Debug)]
#[command(name = "karat", version, about = "Frappe-compatible server in Rust")]
pub struct Cli {
    #[command(flatten)]
    pub global: GlobalOpts,
    #[command(subcommand)]
    pub command: Command,
}

/// Global options (`bench_helper.py:app_group`: `--site`, `--verbose`, `--force`; `--profile` is not ported) plus the
/// Karat directories (`--sites`/`KARAT_SITES`, `--apps`/`KARAT_APPS`, `--assets`/`KARAT_ASSETS`). All are `global`, so
/// they may be written before or after the command name (`karat serve --sites x` still works as in M1-M4).
#[derive(clap::Args, Debug, Clone, PartialEq, Eq)]
pub struct GlobalOpts {
    /// Site name, or `all` for all sites in the sites directory (`bench --site`).
    #[arg(long, global = true)]
    pub site: Option<String>,
    /// Sites directory (`common_site_config.json`, `<site>/site_config.json`).
    #[arg(long, global = true, env = "KARAT_SITES", default_value = "var/sites")]
    pub sites: PathBuf,
    /// App source directory (D-3). An app without `<apps>/<app>/<app>/` is served from the binary.
    #[arg(long, global = true, env = "KARAT_APPS", default_value = "var/apps")]
    pub apps: PathBuf,
    /// Desk assets directory built by bench; without an `assets.json` there the embedded bundle is used, if any.
    #[arg(
        long,
        global = true,
        env = "KARAT_ASSETS",
        default_value = "var/assets"
    )]
    pub assets: PathBuf,
    /// Verbose output (`bench --verbose`).
    #[arg(long, global = true)]
    pub verbose: bool,
    /// Force (`bench --force`).
    #[arg(long, global = true)]
    pub force: bool,
}

/// Subcommands of `karat`.
#[derive(Subcommand, Debug)]
pub enum Command {
    /// Run the HTTP and realtime server.
    Serve(serve::ServeArgs),
    /// Run the Redis job queue worker (`bench worker`; does not run with `KARAT_JOBS_BACKEND=inline`).
    Worker(worker::WorkerArgs),
    /// Run the scheduler (`bench schedule`; Redis leader lease, a second process becomes the standby).
    Schedule(schedule::ScheduleArgs),
    /// Run web, worker, and scheduler in one process for development (`bench start`, FR-CLI-5).
    Dev(dev::DevArgs),
    /// Control the scheduler of a site: enable, disable, pause, resume, status (`bench scheduler`).
    Scheduler(scheduler_cmd::SchedulerArgs),
    /// Enable the scheduler of every site (`bench enable-scheduler`).
    EnableScheduler,
    /// Disable the scheduler of every site (`bench disable-scheduler`).
    DisableScheduler,
    /// Create a new site (`bench new-site`).
    NewSite(newsite::NewSiteArgs),
    /// Back up the site database, config, and files (`bench backup`).
    Backup(backup::BackupArgs),
    /// Restore a site database from an SQL file (`bench restore`).
    Restore(restore::RestoreArgs),
    /// Restore a partial backup into an existing site (`bench partial-restore`).
    PartialRestore(restore::PartialRestoreArgs),
    /// Run patches and sync the schema of every site (`bench migrate`).
    Migrate(migrate::MigrateArgs),
    /// Mark one patch as run without running it (`bench bypass-patch`).
    BypassPatch(migrate::BypassPatchArgs),
    /// Install an app on every site (`bench install-app`).
    InstallApp(apps::InstallAppArgs),
    /// Remove an app from every site together with its DocTypes and data (`bench uninstall-app`).
    UninstallApp(apps::UninstallAppArgs),
    /// List installed apps (`bench list-apps`).
    ListApps(apps::ListAppsArgs),
    /// Take an app out of `installed_apps` without deleting its data (`bench remove-from-installed-apps`).
    RemoveFromInstalledApps(apps::RemoveFromInstalledAppsArgs),
    /// Set the Administrator password of every site (`bench set-admin-password`).
    SetAdminPassword(admin::user::SetAdminPasswordArgs),
    /// Add a new System Manager to every site (`bench add-system-manager`).
    AddSystemManager(admin::user::AddSystemManagerArgs),
    /// Write a value to site_config.json or common_site_config.json (`bench set-config`).
    SetConfig(admin::config_cmd::SetConfigArgs),
    /// Clear the cache, DocType cache, and defaults of every site (`bench clear-cache`).
    ClearCache,
    /// Mode maintenance site on/off (`bench set-maintenance-mode`).
    SetMaintenanceMode(admin::config_cmd::MaintenanceArgs),
    /// Delete a site from the database and the file system (`bench drop-site`).
    DropSite(admin::drop_site::DropSiteArgs),
    /// Show the versions of all installed apps (`bench version`; binary version: `karat --version`).
    Version(admin::version::VersionArgs),
    /// Check the scheduler state and site configuration that Karat does not support (`bench doctor`). Exit code 1 if
    /// there is an error, 3 if something is not supported.
    Doctor(doctor::DoctorArgs),
    /// Run a registered function as Administrator (`bench execute`, without Python expressions).
    Execute(execute::ExecuteArgs),
    /// Open the MariaDB client with the site credentials (`bench mariadb`).
    #[command(alias = "mariadb")]
    DbConsole(db_console::DbConsoleArgs),
    /// Create a new project: a Karat server for your own Rust apps.
    New(scaffold::NewArgs),
    /// Add a Rust app to the project in this directory (`bench new-app`).
    NewApp(scaffold::NewAppArgs),
}

/// Typed CLI error. Usage errors (`SiteNotSpecifiedError`, `IncorrectSitePath`, and the `CommandFailedError` that
/// `pass_context` turns into `click.UsageError`, `frappe/commands/__init__.py`) exit with code 2, others with 1
/// ([`CliError::exit_code`]).
#[derive(Debug)]
pub enum CliError {
    /// `frappe.exceptions.SiteNotSpecifiedError`.
    SiteNotSpecified,
    /// `frappe.exceptions.IncorrectSitePath`.
    IncorrectSitePath(String),
    /// A name that `frappe.init(site)` rejects ([`sites::check_site_name`]).
    InvalidSiteName(String),
    /// `frappe.exceptions.CommandFailedError` (the command failed with a message for the operator).
    CommandFailed(String),
    Config(karat_core::config::ConfigError),
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// Invalid composition registry (duplicate registration, a required layer is missing).
    Registry(String),
    Backend(karat_jobs::BackendError),
    Db(String),
    /// A Frappe exception from work inside a `Ctx` ([`SiteRunner::run`]).
    Frappe(karat_core::FrappeError),
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::SiteNotSpecified => f.write_str("Please specify --site sitename"),
            CliError::IncorrectSitePath(site) => write!(f, "{site} does not exist."),
            CliError::InvalidSiteName(site) => write!(f, "Invalid site name `{site}`"),
            CliError::CommandFailed(msg) | CliError::Db(msg) => f.write_str(msg),
            CliError::Config(e) => write!(f, "{e}"),
            CliError::Io { path, source } => write!(f, "{}: {source}", path.display()),
            CliError::Registry(msg) => write!(f, "invalid registry: {msg}"),
            CliError::Backend(e) => write!(f, "{e}"),
            CliError::Frappe(e) => write!(f, "{e}"),
        }
    }
}

/// No `source()`: the `Display` of every variant already contains the whole inner error message (repo convention:
/// `{source}` in the error text, e.g. [`karat_core::config::ConfigError`]), and `main.rs` prints the anyhow chain
/// `{e:#}`. `Config`, `Io`, and `Backend` used to return their inner error, so the message was printed twice (three
/// times for a `ConfigError` that also has a `source`), while upstream prints an exception once
/// (`utils/bench_helper.py:handle_exception` `click.echo(exc)`; review G1 G1C-3).
impl std::error::Error for CliError {}

impl From<karat_core::config::ConfigError> for CliError {
    fn from(e: karat_core::config::ConfigError) -> Self {
        CliError::Config(e)
    }
}

impl From<karat_core::apps::AppFilesError> for CliError {
    fn from(e: karat_core::apps::AppFilesError) -> Self {
        match e {
            karat_core::apps::AppFilesError::Io { path, source } => CliError::Io { path, source },
            e => CliError::CommandFailed(e.to_string()),
        }
    }
}

impl From<karat_jobs::BackendError> for CliError {
    fn from(e: karat_jobs::BackendError) -> Self {
        CliError::Backend(e)
    }
}

impl CliError {
    /// Process exit code: 2 for usage errors (`click.UsageError`), 1 for others
    /// (`bench_helper.py:FrappeClickWrapper.invoke` -> `sys.exit(1)`).
    pub fn exit_code(&self) -> u8 {
        match self {
            CliError::SiteNotSpecified
            | CliError::IncorrectSitePath(_)
            | CliError::CommandFailed(_) => 2,
            _ => 1,
        }
    }

    /// The error list of `AppState::new` as one typed error.
    pub fn from_registry(errors: Vec<RegistryError>) -> Self {
        CliError::Registry(
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        )
    }
}

/// Controllers of the framework DocTypes: those of karat-doc, karat-email (M6 S11b), and karat-desk (M6 S14).
pub(crate) fn controllers() -> karat_doc::controller::ControllerRegistry {
    let mut reg = karat_doc::controller::ControllerRegistry::builtin();
    karat_email::register_controllers(&mut reg);
    karat_desk::register_controllers(&mut reg);
    reg
}

/// All feature crates register their methods, session layer, web pages, and jobs; without a job queue (see
/// [`composed_registry`]).
pub fn registry() -> Registry {
    let mut reg = Registry::new();
    // M3-D2: controller registry of karat-doc (ADR 0004); already installed if registry() is called again (tests).
    let _ = karat_doc::controller::install(controllers());
    // M6-D15: the email sender.
    let _ = karat_core::email::install(std::sync::Arc::new(karat_email::queue::Sender));
    karat_sdk::register(&mut reg);
    karat_auth::register(&mut reg);
    // M2-D7: karat-doc writes the login/logout Activity Log (karat-auth) through the AuthEvents bridge.
    reg.auth_events(std::sync::Arc::new(
        karat_doc::activity_log::ActivityLogEvents,
    ));
    // M2-D7: permission service for crates below karat-perm (handle_does_not_exist_error, kanban form meta).
    reg.perm_bridge(std::sync::Arc::new(karat_perm::Bridge));
    // M6 S16 and S18 (R0A-15): a site with an app outside this binary is not served, one that lags behind is held.
    reg.migration_gate(std::sync::Arc::new(serve_versions::ServeVersions::default()));
    karat_meta::register(&mut reg);
    // M5 S10 (M5-D9 a): karat-doc job (`delete_dynamic_links`); karat-doc has no register function of its own.
    karat_doc::delete::register_jobs(&mut reg);
    // M5 S20: Submission Queue (`get_latest_submissions`, `unlock_document`, job `execute_action`).
    karat_doc::submission_queue::register_http(&mut reg);
    // M6 S2: `server_script.enabled` (false) and `get_autocompletion_items` (S-MISC-06).
    karat_doc::server_script::register_http(&mut reg);
    karat_doc::masters::register_http(&mut reg);
    // M6 S6 (U11, DEV-62): Server Script APIs are looked up between the overrides and `get_attr`
    // (`handler.py:execute_cmd`).
    reg.api_gate(|ctx, cmd| Box::pin(karat_doc::server_script::api_gate(ctx, cmd)));
    karat_desk::register(&mut reg);
    karat_email::register(&mut reg);
    karat_realtime::register(&mut reg);
    // M5 S20: guarded NoOp jobs of scheduler_events (S-JOB-02), then D-4 handlers for Unported/Permanent methods that
    // have no handler yet (S-JOB-01; last, so that a real handler wins).
    // M5 S22: backups page methods `get_backup_encryption_key`/`schedule_files_backup` and the job
    // `backup_files_and_notify_user` (they need the `BackupGenerator` of karat-cli; before `register_unported`).
    admin::register(&mut reg);
    // M6 S6 (FR-SDK-1): methods, jobs, and CLI functions of Rust apps compiled into this binary.
    app::register(&mut reg);
    migrate::search_index::register(&mut reg);
    karat_jobs::manifest::register(&mut reg);
    karat_jobs::manifest::register_unported(&mut reg);
    // M5 S20: LPOP/SISMEMBER on redis_cache for `save_to_db` and `has_app_updates` (karat-desk is without karat-jobs).
    karat_desk::deferred_insert::install_raw_cache(std::sync::Arc::new(schedule::JobsRawCache));
    reg
}

/// [`registry`] plus the job queue of `KARAT_JOBS_BACKEND` (M5-D9 g; default `redis` since the S10 switch `658f1a7`,
/// `inline` = in-process jobs after commit, DEV-29), installed after all feature crates have registered their jobs. The
/// number of sites for the `_check_queue_size` limit is counted from the sites directory (`_site_count` =
/// `len(get_sites())`).
pub fn composed_registry(opts: &GlobalOpts) -> Result<Registry, CliError> {
    let backend = karat_jobs::JobsBackend::from_env()?;
    let site_count = sites::all_sites(&opts.sites).map_or(1, |s| s.len().max(1));
    let mut reg = registry();
    karat_jobs::install(&mut reg, backend, site_count)?;
    Ok(reg)
}

/// Runs the command of `cli` (called by [`app::run_apps`] after tracing and the Rust apps are installed).
pub async fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Command::Serve(args) => serve::serve(&cli.global, args).await,
        Command::Worker(args) => worker::worker(&cli.global, args).await,
        Command::Schedule(args) => schedule::schedule(&cli.global, args).await,
        Command::Dev(args) => dev::dev(&cli.global, args).await,
        Command::Scheduler(args) => scheduler_cmd::scheduler(&cli.global, args).await,
        Command::EnableScheduler => scheduler_cmd::toggle_all(&cli.global, true).await,
        Command::DisableScheduler => scheduler_cmd::toggle_all(&cli.global, false).await,
        Command::NewSite(args) => newsite::new_site(&cli.global, args).await,
        Command::Backup(args) => backup::backup(&cli.global, args).await,
        Command::Restore(args) => restore::restore(&cli.global, args).await,
        Command::PartialRestore(args) => restore::partial_restore(&cli.global, args).await,
        Command::Migrate(args) => migrate::migrate(&cli.global, args).await,
        Command::BypassPatch(args) => migrate::bypass_patch(&cli.global, args).await,
        Command::InstallApp(args) => apps::install_app(&cli.global, args).await,
        Command::UninstallApp(args) => apps::uninstall_app(&cli.global, args).await,
        Command::ListApps(args) => apps::list_apps(&cli.global, args).await,
        Command::RemoveFromInstalledApps(args) => {
            apps::remove_from_installed_apps(&cli.global, args).await
        }
        Command::SetAdminPassword(args) => admin::user::set_admin_password(&cli.global, args).await,
        Command::AddSystemManager(args) => {
            admin::user::add_system_manager_cmd(&cli.global, args).await
        }
        Command::SetConfig(args) => Ok(admin::config_cmd::set_config(&cli.global, &args)?),
        Command::ClearCache => admin::clear_cache(&cli.global).await,
        Command::SetMaintenanceMode(args) => {
            Ok(admin::config_cmd::set_maintenance_mode(&cli.global, &args)?)
        }
        Command::DropSite(args) => admin::drop_site::drop_site(&cli.global, args).await,
        Command::Version(args) => Ok(admin::version::version(&cli.global, &args)?),
        Command::Doctor(args) => doctor::doctor(&cli.global, args).await,
        Command::Execute(args) => execute::execute(&cli.global, args).await,
        Command::DbConsole(args) => db_console::db_console(&cli.global, args).await,
        Command::New(args) => Ok(scaffold::new(&args)?),
        Command::NewApp(args) => Ok(scaffold::new_app(&args)?),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_http::{AppConfig, AppState};
    use std::net::SocketAddr;

    fn parse(args: &[&str]) -> (GlobalOpts, serve::ServeArgs) {
        match Cli::try_parse_from(args) {
            Ok(Cli {
                global,
                command: Command::Serve(a),
            }) => (global, a),
            Ok(other) => panic!("not serve: {other:?}"),
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn bind_default_dual_stack() {
        // KARAT_BIND from the developer's environment would change the default; this test only makes sense without that
        // env.
        if std::env::var_os("KARAT_BIND").is_some() {
            return;
        }
        let (_, a) = parse(&["karat", "serve"]);
        assert_eq!(
            a.bind,
            [
                "127.0.0.1:8021".parse::<SocketAddr>().unwrap(),
                "[::1]:8021".parse().unwrap()
            ]
        );
    }

    #[test]
    fn repeated_and_comma_separated_bind() {
        let (g, a) = parse(&[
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
        assert_eq!(g.sites, PathBuf::from("x/sites"));
    }

    /// Global options may come before or after the command name (`bench --site x <cmd>`); `--site all` as is.
    #[test]
    fn global_options_anywhere() {
        let (g, _) = parse(&[
            "karat",
            "--site",
            "all",
            "--verbose",
            "serve",
            "--apps",
            "a/apps",
            "--force",
        ]);
        assert_eq!(g.site.as_deref(), Some("all"));
        assert!(g.verbose && g.force);
        assert_eq!(g.apps, PathBuf::from("a/apps"));
        if std::env::var_os("KARAT_SITES").is_none() {
            let (g, _) = parse(&["karat", "serve"]);
            assert_eq!(g.sites, PathBuf::from("var/sites"));
            assert_eq!(g.site, None);
        }
    }

    /// `karat --version` is still the binary version; `karat --help` still contains `serve`.
    #[test]
    fn version_and_help() {
        let e = Cli::try_parse_from(["karat", "--version"]).unwrap_err();
        assert_eq!(e.kind(), clap::error::ErrorKind::DisplayVersion);
        assert_eq!(
            e.to_string().trim(),
            format!("karat {}", env!("CARGO_PKG_VERSION"))
        );
        let e = Cli::try_parse_from(["karat", "--help"]).unwrap_err();
        assert_eq!(e.kind(), clap::error::ErrorKind::DisplayHelp);
        let help = e.to_string();
        assert!(help.contains("serve"), "{help}");
        assert!(help.contains("--site"), "{help}");
    }

    /// K18: without env/flag the default pool stays `DEFAULT_MAX_CONNECTIONS`; the flag is passed on as is.
    #[test]
    fn default_and_flag_db_pool() {
        if std::env::var_os("KARAT_DB_MAX_CONNECTIONS").is_none() {
            assert_eq!(
                parse(&["karat", "serve"]).1.db_max_connections,
                karat_db::DEFAULT_MAX_CONNECTIONS
            );
        }
        let (_, a) = parse(&["karat", "serve", "--db-max-connections", "8"]);
        assert_eq!(a.db_max_connections, 8);
    }

    /// K18: an invalid value is rejected with a typed error (start fails), not silently rounded.
    #[test]
    fn invalid_db_pool_rejected() {
        use serve::{PoolSizeError, parse_pool_size};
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
                panic!("{bad} accepted");
            };
            assert_eq!(e.kind(), clap::error::ErrorKind::ValueValidation, "{bad}");
            assert!(e.to_string().contains("DB pool size"), "{e}");
        }
    }

    #[test]
    fn composed_registry_is_valid() {
        let config = AppConfig::default();
        assert!(AppState::new(config, registry()).is_ok());
    }

    /// The Print Format controller is in karat-desk; the built-in registry of karat-doc rejects its save (D-4).
    #[test]
    fn composition_contains_print_format_controller() {
        use karat_doc::controller::{ControllerRegistry, Status};
        let meta = karat_core::DocMeta::new("Print Format");
        assert!(matches!(controllers().status(&meta), Status::Ported(_)));
        let builtin = ControllerRegistry::builtin();
        assert!(matches!(builtin.status(&meta), Status::Unported));
    }

    /// The login/logout Activity Log (karat-auth `feed`) is only written if the AuthEvents bridge is installed.
    #[test]
    fn registry_installs_auth_events() {
        assert!(registry().get_auth_events().is_some());
    }

    /// `handle_does_not_exist_error` and `__kanban_column_fields` need the permission bridge (M2-D7).
    #[test]
    fn registry_installs_perm_bridge() {
        assert!(registry().get_perm_bridge().is_some());
    }

    /// The Server Script API gate (U11) is installed.
    #[test]
    fn registry_installs_api_gate() {
        assert!(registry().get_api_gate().is_some());
    }

    /// M5-D9 g: the composition installs the default job queue (`redis` since S10) and is still valid for `AppState`.
    #[test]
    fn composition_installs_job_queue() {
        if std::env::var_os(karat_jobs::JOBS_BACKEND_ENV).is_some() {
            return;
        }
        let opts = GlobalOpts {
            site: None,
            sites: PathBuf::from("/tidak/ada"),
            apps: PathBuf::from("var/apps"),
            assets: PathBuf::from("var/assets"),
            verbose: false,
            force: false,
        };
        let reg = composed_registry(&opts).unwrap();
        assert!(reg.get_job_queue().is_some());
        assert!(AppState::new(AppConfig::default(), reg).is_ok());
    }

    #[test]
    fn error_exit_codes() {
        assert_eq!(CliError::SiteNotSpecified.exit_code(), 2);
        assert_eq!(
            CliError::SiteNotSpecified.to_string(),
            "Please specify --site sitename"
        );
        assert_eq!(
            CliError::IncorrectSitePath("x.localhost".into()).exit_code(),
            2
        );
        assert_eq!(
            CliError::IncorrectSitePath("x.localhost".into()).to_string(),
            "x.localhost does not exist."
        );
        assert_eq!(CliError::Db("x".into()).exit_code(), 1);
        let e = CliError::Frappe(karat_core::FrappeError::new(
            karat_core::ExcType::ValidationError,
            "failed",
        ));
        assert_eq!(e.to_string(), "frappe.exceptions.ValidationError: failed");
    }

    /// G1C-3 (review G1): `main.rs` prints `Error: {e:#}`; every inner error message is printed exactly once.
    #[test]
    fn cli_error_printed_once() {
        let printed = |e: CliError| format!("{:#}", anyhow::Error::from(e));
        let backend = karat_jobs::JobsBackend::parse(Some("rq")).unwrap_err();
        let msg = backend.to_string();
        assert_eq!(printed(CliError::Backend(backend)), msg);

        // `ConfigError::Invalid` with a serde_json `source` (corrupt common_site_config.json).
        let dir = std::env::temp_dir().join(format!("karat-cli-g1c3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("common_site_config.json");
        std::fs::write(&path, "{").unwrap();
        let invalid = karat_core::config::common_site_config(&dir).unwrap_err();
        std::fs::remove_dir_all(&dir).unwrap();
        let inner = std::error::Error::source(&invalid).unwrap().to_string();
        let out = printed(CliError::Config(invalid));
        assert_eq!(out, format!("{} is invalid: {inner}", path.display()));
        assert_eq!(out.matches(&inner).count(), 1, "{out}");

        let lock = karat_core::config::ConfigError::LockTimeout {
            lock_name: "site_config".into(),
            path: PathBuf::from("locks/site_config.lock"),
        };
        let msg = lock.to_string();
        assert_eq!(printed(CliError::Config(lock)), msg);

        let io = CliError::Io {
            path: PathBuf::from("sites/x"),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "not found"),
        };
        assert_eq!(printed(io), "sites/x: not found");
    }
}
