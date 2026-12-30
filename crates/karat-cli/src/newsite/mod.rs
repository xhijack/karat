//! `karat new-site SITE` (FR-CLI-2): port of `frappe/commands/site.py:new_site` and `frappe/installer.py:_new_site`,
//! `install_db`, `make_conf`, `make_site_config` (v16.63.1). MariaDB only (D3 of the SPEC); there is no `--source-sql`,
//! its equivalent is `karat restore`. The root connection and bootstrap are native, without the `mariadb` client binary
//! ([`database`]).
//!
//! `--verbose` and `--force` are global options [`GlobalOpts`]. A failure halfway leaves a half-finished DB and site
//! directory, as upstream; the rollback is only offered in a terminal.

pub mod database;

use crate::GlobalOpts;
use crate::install::{InstallOpts, install_app};
use crate::restore::{Stop, io_stop};
use crate::site_lock::{self, SiteLocks};
use crate::sites::SiteRunner;
use database::Root;
use karat_core::config::{self, ConfigError, SiteConfig};
use karat_db::manager::ManagerError;
use serde_json::{Map, Value as Json};
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Options of `bench new-site`.
#[derive(clap::Args, Debug, Clone, Default)]
pub struct NewSiteArgs {
    /// Name of the new site.
    #[arg(value_name = "SITE")]
    pub name: String,
    /// Database name (default `_` followed by 16 random characters).
    #[arg(long)]
    pub db_name: Option<String>,
    /// Password of the database user (default random).
    #[arg(long)]
    pub db_password: Option<String>,
    /// Database type.
    #[arg(long, default_value = "mariadb", value_parser = ["mariadb"])]
    pub db_type: String,
    /// Host database.
    #[arg(long)]
    pub db_host: Option<String>,
    /// Port database.
    #[arg(long)]
    pub db_port: Option<u16>,
    /// MariaDB root user (default `root`).
    #[arg(long, visible_alias = "mariadb-root-username")]
    pub db_root_username: Option<String>,
    /// MariaDB root password (default `mariadb_root_password` from the config, then a prompt).
    #[arg(long, visible_alias = "mariadb-root-password")]
    pub db_root_password: Option<String>,
    /// Socket MariaDB.
    #[arg(long, visible_alias = "mariadb-db-socket", env = "MYSQL_UNIX_PORT")]
    pub db_socket: Option<String>,
    /// Deprecated: same as `--mariadb-user-host-login-scope='%'`.
    #[arg(long)]
    pub no_mariadb_socket: bool,
    /// Host that the database user logs in from (default the host in use now).
    #[arg(long)]
    pub mariadb_user_host_login_scope: Option<String>,
    /// Administrator password (default `admin_password` from the config, then a prompt).
    #[arg(long)]
    pub admin_password: Option<String>,
    /// Install an app after frappe (repeatable).
    #[arg(long)]
    pub install_app: Vec<String>,
    /// Make this site the `default_site`.
    #[arg(long)]
    pub set_default: bool,
    /// Create the user and database (default).
    #[arg(long, overrides_with = "no_setup_db")]
    pub setup_db: bool,
    /// The database and user are already set up; only fill them.
    #[arg(long, overrides_with = "setup_db")]
    pub no_setup_db: bool,
    /// Existing database user (default same as the database name).
    #[arg(long)]
    pub db_user: Option<String>,
}

impl From<ConfigError> for Stop {
    fn from(e: ConfigError) -> Self {
        Stop::Err(e.to_string())
    }
}

impl From<ManagerError> for Stop {
    fn from(e: ManagerError) -> Self {
        Stop::Err(e.to_string())
    }
}

/// What is undone if the creation fails and the operator agrees (`rollback_callback`), in the order it was recorded.
#[derive(Debug, Default)]
struct Rollback {
    /// Held while the operator is asked and while the directory is deleted.
    locks: SiteLocks,
    site_dir: Option<PathBuf>,
    database: Option<DatabaseRollback>,
}

#[derive(Debug)]
struct DatabaseRollback {
    conf: SiteConfig,
    root: Root,
    db_name: String,
    db_user: String,
}

impl Rollback {
    async fn run(self) -> Result<(), Stop> {
        if let Some(dir) = self.site_dir {
            std::fs::remove_dir_all(&dir).map_err(io_stop(&dir))?;
        }
        if let Some(d) = self.database {
            database::drop_user_and_database(&d.conf, &d.root, &d.db_name, &d.db_user).await?;
        }
        drop(self.locks);
        Ok(())
    }
}

/// Rejects an unusable config before any file is touched. A rejection after [`make_site_dirs`] would
/// offer the rollback, which deletes the old site directory together with its `encryption_key`.
fn check_config(sites: &Path, site: &str, site_dir: &Path) -> Result<(), Stop> {
    if site_dir.join("site_config.json").exists() {
        return database::check_conf(&config::site_config(sites, Some(site))?);
    }
    let common = config::common_site_config(sites)?;
    karat_db::refuse_tls(&common).map_err(|e| Stop::Err(e.to_string()))
}

/// `karat new-site`.
pub async fn new_site(opts: &GlobalOpts, args: NewSiteArgs) -> anyhow::Result<()> {
    crate::signals::install()?;
    let site = args.name.clone();
    if let Err(e) = crate::sites::check_site_name(&site) {
        eprintln!("{e}");
        crate::backup::exit_now(1);
    }
    let files = crate::app_config::app_files(opts);
    let is_app = files.apps().contains(&site) || karat_sdk::app::apps().get(&site).is_some();
    if is_app {
        println!("Your bench has an app called {site}, please choose another name for the site.");
        crate::backup::exit_now(1);
    }
    let mut scope = args.mariadb_user_host_login_scope.clone();
    if args.no_mariadb_socket {
        println!(
            "--no-mariadb-socket is DEPRECATED; use --mariadb-user-host-login-scope='%' (wildcard) or \
             --mariadb-user-host-login-scope=<myhostscope>, instead. The name of this option was misleading: it had \
             nothing to do with sockets."
        );
        scope = Some("%".to_owned());
    }
    let mut rollback = Rollback::default();
    let mut result = create(opts, &args, scope.as_deref(), &mut rollback).await;
    if result.is_ok() && args.set_default {
        result = set_default(&opts.sites, &site);
    }
    match result {
        Ok(()) => Ok(()),
        Err(Stop::Exit(code)) => crate::backup::exit_now(code),
        Err(Stop::Err(message)) => {
            eprintln!("{message}");
            if rollback.site_dir.is_some() && std::io::stdin().is_terminal() {
                offer_rollback(rollback).await;
            }
            crate::backup::exit_now(1)
        }
    }
}

/// `click.confirm("Site creation failed, ...", abort=True)` and then `rollback_callback.run()`.
async fn offer_rollback(rollback: Rollback) {
    print!("Site creation failed, do you want to rollback the site? [y/N]: ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    if !matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        println!("Aborted!");
        return;
    }
    match rollback.run().await {
        Ok(()) | Err(Stop::Exit(_)) => {}
        Err(Stop::Err(message)) => eprintln!("{message}"),
    }
}

/// `_new_site(...)`.
async fn create(
    opts: &GlobalOpts,
    args: &NewSiteArgs,
    scope: Option<&str>,
    rollback: &mut Rollback,
) -> Result<(), Stop> {
    let site = args.name.as_str();
    let site_dir = opts.sites.join(site);
    if !opts.force && site_dir.exists() {
        println!("Site {site} already exists, use `--force` to proceed anyway");
        return Err(Stop::Exit(1));
    }
    check_config(&opts.sites, site, &site_dir)?;
    let db_name = match args.db_name.as_deref().filter(|s| !s.is_empty()) {
        Some(name) => name.to_owned(),
        None => format!("_{}", random_hash()?),
    };
    let enable_scheduler = scheduler_enabled(opts, site).await;
    make_site_dirs(&site_dir)?;
    rollback.locks = SiteLocks::from(&site_dir, site_lock::NEW_SITE, Duration::from_secs(1))?;
    // After the locks: the rollback deletes a directory that another command may be using.
    rollback.site_dir = Some(site_dir.clone());

    // `install_db`.
    config::make_site_config(&site_dir, site_config(args, &db_name)?)?;
    let conf = config::site_config(&opts.sites, Some(site))?;
    if !args.no_setup_db {
        let root = Root::resolve(
            &conf,
            args.db_root_username.as_deref(),
            args.db_root_password.as_deref(),
        )?;
        database::setup_database(&conf, &root, opts.force, opts.verbose, scope).await?;
        let db_user = args.db_user.clone().filter(|s| !s.is_empty());
        rollback.database = Some(DatabaseRollback {
            conf: conf.clone(),
            root,
            db_user: db_user.unwrap_or_else(|| db_name.clone()),
            db_name,
        });
    }
    let files = crate::app_config::app_files(opts);
    database::bootstrap_database(site, &conf, &files, opts.verbose).await?;

    let runner = SiteRunner::new(opts).await?;
    crate::restore::purge_site_cache(&runner, site).await?;
    let mut apps = vec!["frappe".to_owned()];
    if let Some(list) = conf.get("install_apps").and_then(Json::as_array) {
        apps.extend(list.iter().filter_map(|v| v.as_str().map(str::to_owned)));
    }
    apps.extend(args.install_app.iter().cloned());
    let admin_password = conf
        .str("admin_password")
        .filter(|s| !s.is_empty())
        .or(args.admin_password.as_deref())
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let install = InstallOpts {
        verbose: opts.verbose,
        ..InstallOpts::default()
    };
    runner
        .run(site, move |ctx| {
            Box::pin(async move {
                for (i, app) in apps.iter().enumerate() {
                    install_app(ctx, app, &install).await?;
                    // Only the first frappe: `install_apps` and `--install-app` may name it again.
                    if i == 0 {
                        // `utils/install.py:after_install`: the Administrator user itself comes from the seed.
                        let password = match admin_password.clone() {
                            Some(password) => password,
                            None => crate::admin::getpass::getpass("Set Administrator password: ")
                                .map_err(karat_core::FrappeError::internal)?,
                        };
                        karat_auth::password::update_password(
                            ctx,
                            "Administrator",
                            &password,
                            false,
                        )
                        .await?;
                        brand(ctx).await?;
                        // `after_install` (65): saved even if a later app fails.
                        crate::install::commit(ctx).await?;
                    }
                }
                crate::scheduler_cmd::toggle_scheduler(ctx, enable_scheduler).await
            })
        })
        .await?;
    // The config is read again: `install_app` writes `installed_apps`.
    let conf = config::site_config(&opts.sites, Some(site))?;
    crate::restore::print_scheduler_status(&conf, site, enable_scheduler);
    // `--force` on a site that a migrate or restore left behind.
    crate::migrate::all_sites::after_replace(&runner, site).await?;
    Ok(())
}

/// Default name of a new site, used by email titles and Desk (DEV-118); the user changes it in System Settings and
/// Website Settings. Not part of `install_app`, whose content is compared with `bench new-site`.
async fn brand(ctx: &mut karat_core::Ctx) -> karat_core::FrappeResult<()> {
    let sql = "UPDATE `tabSingles` SET `value` = 'Karat' WHERE `field` = 'app_name' AND `value` = 'Frappe' AND \
               `doctype` IN ('System Settings', 'Website Settings')";
    karat_db::execute(&mut ctx.db, sql, &[]).await?;
    Ok(())
}

/// `get_conf_params` + `make_site_config`: the content of a new `site_config.json`.
fn site_config(args: &NewSiteArgs, db_name: &str) -> Result<Map<String, Json>, Stop> {
    let given = |v: &Option<String>| v.clone().filter(|s| !s.is_empty());
    let mut out = Map::new();
    let password = match given(&args.db_password) {
        Some(password) => password,
        None => random_string(16)?,
    };
    out.insert("db_name".into(), db_name.into());
    out.insert("db_password".into(), password.into());
    out.insert("db_type".into(), args.db_type.as_str().into());
    if let Some(socket) = given(&args.db_socket) {
        out.insert("db_socket".into(), socket.into());
    }
    if let Some(host) = given(&args.db_host) {
        out.insert("db_host".into(), host.into());
    }
    if let Some(port) = args.db_port.filter(|p| *p != 0) {
        out.insert("db_port".into(), port.into());
    }
    let user = given(&args.db_user).unwrap_or_else(|| db_name.to_owned());
    out.insert("db_user".into(), user.into());
    Ok(out)
}

fn random_hash() -> Result<String, Stop> {
    karat_core::random::generate_hash(16).map_err(|e| Stop::Err(e.to_string()))
}

/// `utils/__init__.py:random_string(length)`: ASCII letters and digits from a CSPRNG, without bias.
fn random_string(length: usize) -> Result<String, Stop> {
    const ALPHABET: &[u8; 62] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut out = String::with_capacity(length);
    while out.len() < length {
        let hex = karat_core::random::generate_hash(64).map_err(|e| Stop::Err(e.to_string()))?;
        let bytes = (0..hex.len())
            .step_by(2)
            .filter_map(|i| hex.get(i..i + 2))
            .filter_map(|b| usize::from_str_radix(b, 16).ok());
        // 248 = 4 * 62: bytes above it are dropped so that every character is equally likely.
        for b in bytes.filter(|b| *b < 248).take(length - out.len()) {
            out.push(char::from(ALPHABET[b % 62]));
        }
    }
    Ok(out)
}

/// `clear_site_locks()` + `make_site_dirs()`. The [`site_lock::ORDER`] locks are left alone: a new file of the same
/// name could be locked although the old one is still held, and a `flock` never goes stale because it is released when
/// its process dies.
pub(crate) fn make_site_dirs(site_dir: &Path) -> Result<(), Stop> {
    let kept = site_lock::ORDER.map(|(name, _)| format!("{name}.lock"));
    for entry in std::fs::read_dir(site_dir.join("locks"))
        .into_iter()
        .flatten()
        .flatten()
    {
        if !kept.iter().any(|name| entry.file_name() == name.as_str()) {
            let path = entry.path();
            let _ = std::fs::remove_file(&path).or_else(|_| std::fs::remove_dir_all(&path));
        }
    }
    for dir in [
        "public/files",
        "private/backups",
        "private/files",
        "locks",
        "logs",
    ] {
        let path = site_dir.join(dir);
        std::fs::create_dir_all(&path).map_err(io_stop(&path))?;
    }
    Ok(())
}

/// `_is_scheduler_enabled(site)`: the value in the old site DB before it is overwritten; any error = `false`.
async fn scheduler_enabled(opts: &GlobalOpts, site: &str) -> bool {
    if !opts.sites.join(site).join("site_config.json").exists() {
        return false;
    }
    let Ok(runner) = SiteRunner::new(opts).await else {
        return false;
    };
    let read = runner.run(site, |ctx| {
        Box::pin(async move { Ok(ctx.system_settings.truthy("enable_scheduler")) })
    });
    read.await.unwrap_or(false)
}

/// `use(site)`: `default_site` in `common_site_config.json`.
fn set_default(sites: &Path, site: &str) -> Result<(), Stop> {
    config::update_common_site_config(sites, "default_site", site.into())?;
    println!("Current Site set to {site}");
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::config::FileLock;

    #[test]
    fn random_strings() {
        let (a, b) = (random_string(16).unwrap(), random_string(16).unwrap());
        assert_eq!((a.len(), b.len()), (16, 16));
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(a, b);
        assert_eq!(random_string(200).unwrap().len(), 200);
    }

    /// The old `locks/` is dropped before the directories are created (`clear_site_locks`, also on the restore path);
    /// other content stays intact. A lock that another command holds still refuses a second holder.
    #[test]
    fn site_directory() {
        let hash = karat_core::random::generate_hash(8).unwrap();
        let dir = std::env::temp_dir().join(format!("s07-dirs-{hash}"));
        std::fs::create_dir_all(dir.join("locks")).unwrap();
        std::fs::create_dir_all(dir.join("public/files")).unwrap();
        std::fs::write(dir.join("locks/basi.lock"), "").unwrap();
        let take = |name| FileLock::acquire(&dir, name, Duration::ZERO);
        let held = site_lock::ORDER.map(|(name, _)| take(name).unwrap());
        std::fs::write(dir.join("public/files/tetap.txt"), "x").unwrap();
        assert!(make_site_dirs(&dir).is_ok());
        assert!(!dir.join("locks/basi.lock").exists());
        for (name, _) in site_lock::ORDER {
            assert!(take(name).is_err(), "{name}");
        }
        drop(held);
        for kept in [
            "public/files/tetap.txt",
            "private/backups",
            "private/files",
            "logs",
        ] {
            assert!(dir.join(kept).exists(), "{kept}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// After a failed creation the site locks are held until the rollback is done: its prompt waits without a time
    /// limit.
    #[tokio::test]
    async fn lock_held_until_rollback() {
        let hash = karat_core::random::generate_hash(8).unwrap();
        let sites = std::env::temp_dir().join(format!("s18-rollback-{hash}"));
        std::fs::create_dir_all(&sites).unwrap();
        std::fs::write(sites.join("common_site_config.json"), "{}").unwrap();
        let opts = GlobalOpts {
            site: None,
            sites: sites.clone(),
            apps: sites.join("apps"),
            assets: sites.join("assets"),
            verbose: false,
            force: false,
        };
        let args = NewSiteArgs {
            name: "x.localhost".into(),
            db_type: "mariadb".into(),
            db_socket: Some("/tidak/ada.sock".into()),
            db_root_username: Some("root".into()),
            db_root_password: Some("x".into()),
            ..NewSiteArgs::default()
        };
        let mut rollback = Rollback::default();
        assert!(create(&opts, &args, None, &mut rollback).await.is_err());
        let dir = sites.join("x.localhost");
        for (name, _) in site_lock::ORDER.into_iter().skip(1) {
            let second = FileLock::acquire(&dir, name, Duration::ZERO);
            assert!(second.is_err(), "{name}");
        }
        assert!(rollback.run().await.is_ok());
        assert!(!dir.exists());
        std::fs::remove_dir_all(&sites).unwrap();
    }

    /// Optional keys are only written if given; `db_user` is always there.
    #[test]
    fn site_config_content() {
        let mut args = NewSiteArgs {
            db_type: "mariadb".into(),
            db_password: Some("p".into()),
            ..NewSiteArgs::default()
        };
        let json = |args: &NewSiteArgs| Json::Object(site_config(args, "_x").ok().unwrap());
        assert_eq!(
            json(&args),
            serde_json::json!({"db_name": "_x", "db_password": "p", "db_type": "mariadb", "db_user": "_x"})
        );
        args.db_host = Some("db".into());
        args.db_port = Some(3307);
        args.db_socket = Some("/run/m.sock".into());
        args.db_user = Some("u".into());
        assert_eq!(
            json(&args),
            serde_json::json!({
                "db_name": "_x", "db_password": "p", "db_type": "mariadb", "db_user": "u",
                "db_host": "db", "db_port": 3307, "db_socket": "/run/m.sock",
            })
        );
    }
}
