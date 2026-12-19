//! `karat`: composition root dan perintah CLI (docs/m1/decisions.md "Kontrak antar-tahap"; M5-D15, cli C1).
//!
//! Sejak M5 (S5) `karat-cli` menjadi lib + bin: [`Cli`] (opsi global [`GlobalOpts`] padanan `bench --site <s|all>
//! [--verbose] [--force]`, `frappe/utils/bench_helper.py:app_group`), resolusi site [`sites::get_sites`], `Ctx` latar
//! per site [`sites::SiteRunner`] (dipakai worker, scheduler, `karat dev`, perintah admin), dan komposisi registri
//! [`registry`] yang sama untuk `karat serve` dan perintah lain. Modul perintah tahap lain (S10 worker, S20
//! scheduler, S21/S22 backup dan admin) mendaftarkan subperintah di [`Command`].

pub mod admin;
pub mod backup;
pub mod dev;
pub mod mariadb;
pub mod restore;
pub mod schedule;
pub mod scheduler_cmd;
pub mod serve;
pub mod signals;
pub mod sites;
pub mod worker;

pub use sites::{SiteRunner, get_site, get_sites};

use clap::{Parser, Subcommand};
use karat_http::{Registry, RegistryError};
use std::path::PathBuf;

/// `karat [opsi global] <perintah>`. `karat --version` = versi binary Karat (clap); `karat version` (S22) meniru
/// `bench version` (D-CLI-5).
#[derive(Parser, Debug)]
#[command(name = "karat", version, about = "Server Frappe-compatible dalam Rust")]
pub struct Cli {
    #[command(flatten)]
    pub global: GlobalOpts,
    #[command(subcommand)]
    pub command: Command,
}

/// Opsi global (`bench_helper.py:app_group`: `--site`, `--verbose`, `--force`; `--profile` tidak di-port) ditambah
/// direktori Karat (`--sites`/`KARAT_SITES`, `--apps`/`KARAT_APPS`). Semuanya `global`, jadi boleh ditulis sebelum
/// atau sesudah nama perintah (`karat serve --sites x` tetap berlaku seperti M1-M4).
#[derive(clap::Args, Debug, Clone, PartialEq, Eq)]
pub struct GlobalOpts {
    /// Nama site, atau `all` untuk semua site di direktori sites (`bench --site`).
    #[arg(long, global = true)]
    pub site: Option<String>,
    /// Direktori sites (`common_site_config.json`, `<site>/site_config.json`).
    #[arg(long, global = true, env = "KARAT_SITES", default_value = "var/sites")]
    pub sites: PathBuf,
    /// Direktori source app (D-3).
    #[arg(long, global = true, env = "KARAT_APPS", default_value = "var/apps")]
    pub apps: PathBuf,
    /// Keluaran rinci (`bench --verbose`).
    #[arg(long, global = true)]
    pub verbose: bool,
    /// Paksa (`bench --force`).
    #[arg(long, global = true)]
    pub force: bool,
}

/// Subperintah `karat`.
#[derive(Subcommand, Debug)]
pub enum Command {
    /// Jalankan server HTTP dan realtime.
    Serve(serve::ServeArgs),
    /// Jalankan worker antrean job Redis (`bench worker`; butuh `KARAT_JOBS_BACKEND=redis`).
    Worker(worker::WorkerArgs),
    /// Jalankan scheduler (`bench schedule`; lease pemimpin Redis, proses kedua menjadi cadangan).
    Schedule(schedule::ScheduleArgs),
    /// Web, worker, dan scheduler dalam satu proses untuk pengembangan (`bench start`, FR-CLI-5).
    Dev(dev::DevArgs),
    /// Kendalikan scheduler site: enable, disable, pause, resume, status (`bench scheduler`).
    Scheduler(scheduler_cmd::SchedulerArgs),
    /// Aktifkan scheduler setiap site (`bench enable-scheduler`).
    EnableScheduler,
    /// Matikan scheduler setiap site (`bench disable-scheduler`).
    DisableScheduler,
    /// Backup database site, config, dan berkas (`bench backup`).
    Backup(backup::BackupArgs),
    /// Pulihkan database site dari berkas SQL (`bench restore`).
    Restore(restore::RestoreArgs),
    /// Pulihkan backup partial ke site yang ada (`bench partial-restore`).
    PartialRestore(restore::PartialRestoreArgs),
    /// Set password Administrator setiap site (`bench set-admin-password`).
    SetAdminPassword(admin::user::SetAdminPasswordArgs),
    /// Tambah System Manager baru ke setiap site (`bench add-system-manager`).
    AddSystemManager(admin::user::AddSystemManagerArgs),
    /// Tulis nilai ke site_config.json atau common_site_config.json (`bench set-config`).
    SetConfig(admin::config_cmd::SetConfigArgs),
    /// Bersihkan cache, cache DocType, dan defaults setiap site (`bench clear-cache`).
    ClearCache,
    /// Mode maintenance site on/off (`bench set-maintenance-mode`).
    SetMaintenanceMode(admin::config_cmd::MaintenanceArgs),
    /// Hapus site dari database dan sistem berkas (`bench drop-site`).
    DropSite(admin::drop_site::DropSiteArgs),
    /// Versi semua app terpasang (`bench version`; versi binary: `karat --version`).
    Version(admin::version::VersionArgs),
}

/// Galat CLI bertipe. Galat pemakaian (`SiteNotSpecifiedError`, `IncorrectSitePath`, `CommandFailedError` yang
/// diubah `pass_context` menjadi `click.UsageError`, `frappe/commands/__init__.py`) keluar dengan kode 2, lainnya 1
/// ([`CliError::exit_code`]).
#[derive(Debug)]
pub enum CliError {
    /// `frappe.exceptions.SiteNotSpecifiedError`.
    SiteNotSpecified,
    /// `frappe.exceptions.IncorrectSitePath`.
    IncorrectSitePath(String),
    /// `frappe.exceptions.CommandFailedError` (perintah gagal dengan pesan untuk operator).
    CommandFailed(String),
    Config(karat_core::config::ConfigError),
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// Registri komposisi tidak valid (pendaftaran ganda, lapisan wajib hilang).
    Registry(String),
    Backend(karat_jobs::BackendError),
    Db(String),
    /// Exception Frappe dari kerja di dalam `Ctx` ([`SiteRunner::run`]).
    Frappe(karat_core::FrappeError),
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::SiteNotSpecified => f.write_str("Please specify --site sitename"),
            CliError::IncorrectSitePath(site) => write!(f, "{site} does not exist."),
            CliError::CommandFailed(msg) | CliError::Db(msg) => f.write_str(msg),
            CliError::Config(e) => write!(f, "{e}"),
            CliError::Io { path, source } => write!(f, "{}: {source}", path.display()),
            CliError::Registry(msg) => write!(f, "registry tidak valid: {msg}"),
            CliError::Backend(e) => write!(f, "{e}"),
            CliError::Frappe(e) => write!(f, "{e}"),
        }
    }
}

/// Tanpa `source()`: `Display` setiap varian sudah memuat seluruh pesan galat dalam (konvensi repo: `{source}` di teks
/// galat, mis. [`karat_core::config::ConfigError`]), dan `main.rs` mencetak rantai anyhow `{e:#}`. Dulu `Config`, `Io`,
/// dan `Backend` mengembalikan galat dalamnya sehingga pesan tercetak dua kali (tiga kali untuk `ConfigError` yang
/// juga ber-`source`), padahal upstream mencetak exception sekali (`utils/bench_helper.py:handle_exception`
/// `click.echo(exc)`; review G1 G1C-3).
impl std::error::Error for CliError {}

impl From<karat_core::config::ConfigError> for CliError {
    fn from(e: karat_core::config::ConfigError) -> Self {
        CliError::Config(e)
    }
}

impl From<karat_jobs::BackendError> for CliError {
    fn from(e: karat_jobs::BackendError) -> Self {
        CliError::Backend(e)
    }
}

impl CliError {
    /// Kode keluar proses: 2 untuk galat pemakaian (`click.UsageError`), 1 untuk lainnya
    /// (`bench_helper.py:FrappeClickWrapper.invoke` -> `sys.exit(1)`).
    pub fn exit_code(&self) -> u8 {
        match self {
            CliError::SiteNotSpecified
            | CliError::IncorrectSitePath(_)
            | CliError::CommandFailed(_) => 2,
            _ => 1,
        }
    }

    /// Daftar galat `AppState::new` sebagai satu galat bertipe.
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

/// Semua crate fitur mendaftarkan method, lapisan sesi, halaman web, dan job; tanpa antrean job (lihat
/// [`composed_registry`]).
pub fn registry() -> Registry {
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
    // M5 S10 (M5-D9 a): job karat-doc (`delete_dynamic_links`); karat-doc tidak punya fungsi register sendiri.
    karat_doc::delete::register_jobs(&mut reg);
    // M5 S20: Submission Queue (`get_latest_submissions`, `unlock_document`, job `execute_action`).
    karat_doc::submission_queue::register_http(&mut reg);
    karat_desk::register(&mut reg);
    karat_realtime::register(&mut reg);
    // M5 S20: job NoOp terjaga scheduler_events (S-JOB-02), lalu handler D-4 untuk method Unported/Permanen yang
    // belum punya handler (S-JOB-01; paling akhir supaya handler nyata menang).
    // M5 S22: method page backups `get_backup_encryption_key`/`schedule_files_backup` dan job
    // `backup_files_and_notify_user` (butuh `BackupGenerator` karat-cli; sebelum `register_unported`).
    admin::register(&mut reg);
    karat_jobs::manifest::register(&mut reg);
    karat_jobs::manifest::register_unported(&mut reg);
    // M5 S20: LPOP/SISMEMBER redis_cache untuk `save_to_db` dan `has_app_updates` (karat-desk tanpa karat-jobs).
    karat_desk::deferred_insert::install_raw_cache(std::sync::Arc::new(schedule::JobsRawCache));
    reg
}

/// [`registry`] ditambah antrean job `KARAT_JOBS_BACKEND` (M5-D9 g; bawaan `redis` sejak peralihan S10 `658f1a7`,
/// `inline` = job in-process sesudah commit, DEV-29),
/// dipasang sesudah semua crate fitur mendaftarkan job-nya. Jumlah site untuk batas `_check_queue_size` dihitung dari
/// direktori sites (`_site_count` = `len(get_sites())`).
pub fn composed_registry(opts: &GlobalOpts) -> Result<Registry, CliError> {
    let backend = karat_jobs::JobsBackend::from_env()?;
    let site_count = sites::all_sites(&opts.sites).map_or(1, |s| s.len().max(1));
    let mut reg = registry();
    karat_jobs::install(&mut reg, backend, site_count)?;
    Ok(reg)
}

/// Jalankan perintah `cli` (dipanggil `main` sesudah tracing dipasang).
pub async fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Command::Serve(args) => serve::serve(&cli.global, args).await,
        Command::Worker(args) => worker::worker(&cli.global, args).await,
        Command::Schedule(args) => schedule::schedule(&cli.global, args).await,
        Command::Dev(args) => dev::dev(&cli.global, args).await,
        Command::Scheduler(args) => scheduler_cmd::scheduler(&cli.global, args).await,
        Command::EnableScheduler => scheduler_cmd::toggle_all(&cli.global, true).await,
        Command::DisableScheduler => scheduler_cmd::toggle_all(&cli.global, false).await,
        Command::Backup(args) => backup::backup(&cli.global, args).await,
        Command::Restore(args) => restore::restore(&cli.global, args).await,
        Command::PartialRestore(args) => restore::partial_restore(&cli.global, args).await,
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
            Ok(other) => panic!("bukan serve: {other:?}"),
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn bind_default_dual_stack() {
        // KARAT_BIND dari lingkungan pengembang akan mengubah default; uji ini hanya bermakna tanpa env itu.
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
    fn bind_berulang_dan_koma() {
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

    /// Opsi global boleh sebelum atau sesudah nama perintah (`bench --site x <cmd>`); `--site all` apa adanya.
    #[test]
    fn opsi_global_di_mana_saja() {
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

    /// `karat --version` tetap versi binary; `karat --help` tetap memuat `serve`.
    #[test]
    fn version_dan_help() {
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

    /// K18: tanpa env/flag pool bawaan tetap `DEFAULT_MAX_CONNECTIONS`; flag diteruskan apa adanya.
    #[test]
    fn pool_db_bawaan_dan_flag() {
        if std::env::var_os("KARAT_DB_MAX_CONNECTIONS").is_none() {
            assert_eq!(
                parse(&["karat", "serve"]).1.db_max_connections,
                karat_db::DEFAULT_MAX_CONNECTIONS
            );
        }
        let (_, a) = parse(&["karat", "serve", "--db-max-connections", "8"]);
        assert_eq!(a.db_max_connections, 8);
    }

    /// K18: nilai tidak valid ditolak dengan error bertipe (start gagal), bukan dibulatkan diam-diam.
    #[test]
    fn pool_db_tidak_valid_ditolak() {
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

    /// M5-D9 g: komposisi memasang antrean job bawaan (`redis` sejak S10) dan tetap valid untuk `AppState`.
    #[test]
    fn komposisi_memasang_antrean_job() {
        if std::env::var_os(karat_jobs::JOBS_BACKEND_ENV).is_some() {
            return;
        }
        let opts = GlobalOpts {
            site: None,
            sites: PathBuf::from("/tidak/ada"),
            apps: PathBuf::from("var/apps"),
            verbose: false,
            force: false,
        };
        let reg = composed_registry(&opts).unwrap();
        assert!(reg.get_job_queue().is_some());
        assert!(AppState::new(AppConfig::default(), reg).is_ok());
    }

    #[test]
    fn kode_keluar_galat() {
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
            "gagal",
        ));
        assert_eq!(e.to_string(), "frappe.exceptions.ValidationError: gagal");
    }

    /// G1C-3 (review G1): `main.rs` mencetak `Error: {e:#}`; setiap pesan galat dalam tercetak tepat sekali.
    #[test]
    fn galat_cli_tercetak_sekali() {
        let printed = |e: CliError| format!("{:#}", anyhow::Error::from(e));
        let backend = karat_jobs::JobsBackend::parse(Some("rq")).unwrap_err();
        let msg = backend.to_string();
        assert_eq!(printed(CliError::Backend(backend)), msg);

        // `ConfigError::Invalid` ber-`source` serde_json (common_site_config.json rusak).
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
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "tidak ada"),
        };
        assert_eq!(printed(io), "sites/x: tidak ada");
    }
}
