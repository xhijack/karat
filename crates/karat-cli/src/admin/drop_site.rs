//! `karat drop-site SITE [--db-root-username] [--db-root-password] [--archived-sites-path] [--no-backup] [--force]`
//! (`frappe/commands/site.py:drop_site`, `_drop_site`, `move`; `database/mariadb/setup_db.py:drop_user_and_database`,
//! `database/db_manager.py:drop_database`/`delete_user`); cli.md 2.3.
//!
//! 1. Without `--no-backup`: `Taking backup of <site>` and then
//!    `scheduled_backup(ignore_files=False, ignore_conf=True, force=True, verbose=True)` and `print_summary()`; a
//!    failure without `--force` -> a message framed with `=` and exit 1.
//! 2. `Dropping site database and user`: a root connection (`get_root_connection`: `--db-root-username` ->
//!    `mariadb_root_login`/`root_login` -> TTY prompt -> `root`; password `--db-root-password` ->
//!    `mariadb_root_password`/`root_password` -> `getpass`), `DROP DATABASE IF EXISTS`, `DROP USER IF EXISTS
//!    '<u>'@'%'`, `DROP USER IF EXISTS '<u>'@'<host select user()>'`.
//! 3. `Moving site to archive under <path>` (default `<bench>/archived/sites`; Karat: `<sites>/../archived/sites`,
//!    `realpath`), `shutil.move` to `<path>/<site>`, `<site>1`, `<site>2`, ... if it already exists.
//!
//! `--force` is a global option (`bench drop-site --force` is local; in Karat it can be in any position).

use super::scheduled;
use crate::backup::BackupArgs;
use crate::mariadb::{DbParams, run_sql, sql_str};
use crate::sites::SiteRunner;
use crate::{CliError, GlobalOpts};
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

/// Options of `drop-site`.
#[derive(clap::Args, Debug, Clone)]
pub struct DropSiteArgs {
    pub site: String,
    /// MariaDB root user (default `root`).
    #[arg(long, visible_aliases = ["mariadb-root-username", "root-login"])]
    pub db_root_username: Option<String>,
    /// Password root MariaDB.
    #[arg(long, visible_aliases = ["mariadb-root-password", "root-password"])]
    pub db_root_password: Option<String>,
    /// Archive directory (default `<bench>/archived/sites`).
    #[arg(long)]
    pub archived_sites_path: Option<PathBuf>,
    /// Do not take a backup before the drop.
    #[arg(long)]
    pub no_backup: bool,
}

/// `get_root_connection()` (the parameters, without a connection).
fn root_params(
    conf: &karat_core::config::SiteConfig,
    args: &DropSiteArgs,
) -> Result<DbParams, CliError> {
    let conf_str = |k: &str| conf.str(k).filter(|s| !s.is_empty()).map(str::to_owned);
    let user = match args
        .db_root_username
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| conf_str("mariadb_root_login"))
        .or_else(|| conf_str("root_login"))
    {
        Some(u) => u,
        None if std::io::stdin().is_terminal() => {
            print!("Enter mysql super user [root]: ");
            let _ = std::io::stdout().flush();
            let mut line = String::new();
            let _ = std::io::stdin().lock().read_line(&mut line);
            let u = line.trim().to_owned();
            if u.is_empty() { "root".to_owned() } else { u }
        }
        None => "root".to_owned(),
    };
    let password = match args
        .db_root_password
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| conf_str("mariadb_root_password"))
        .or_else(|| conf_str("root_password"))
    {
        Some(p) => p,
        // `getpass("MySQL root password: ")`: `/dev/tty`, then stdin (G4C-4, K-M5-76).
        None => super::getpass::getpass("MySQL root password: ").map_err(CliError::from)?,
    };
    Ok(DbParams {
        user,
        password: Some(password),
        ..DbParams::server(conf)
    })
}

/// `drop_user_and_database(db_name, db_user)`.
pub fn drop_user_and_database(
    root: &DbParams,
    db_name: &str,
    db_user: &str,
) -> Result<(), CliError> {
    let db = |e: crate::mariadb::MariaDbError| CliError::Db(e.to_string());
    let who = run_sql(root, None, "select user();\n").map_err(db)?;
    let host = who
        .lines()
        .next()
        .and_then(|l| l.trim().split_once('@'))
        .map(|(_, h)| h.to_owned())
        .unwrap_or_else(|| "%".to_owned());
    let sql = format!(
        "DROP DATABASE IF EXISTS `{}`;\nDROP USER IF EXISTS {}@'%';\nDROP USER IF EXISTS {}@{};\n",
        db_name.replace('`', "``"),
        sql_str(db_user),
        sql_str(db_user),
        sql_str(&host)
    );
    run_sql(root, None, &sql).map_err(db)?;
    Ok(())
}

/// `move(dest_dir, site)`: destination `<dest>/<site>`, then `<site>1`, `<site>2`, ... if it already exists.
pub fn archive_target(dest_dir: &Path, site: &str) -> PathBuf {
    let mut count = 0u64;
    loop {
        let suffix = if count == 0 {
            String::new()
        } else {
            count.to_string()
        };
        let p = dest_dir.join(format!("{site}{suffix}"));
        if !p.exists() {
            return p;
        }
        count += 1;
    }
}

/// `shutil.move`: `rename`, or copy and then delete across file systems.
fn move_dir(from: &Path, to: &Path) -> Result<(), CliError> {
    let io = |path: &Path| {
        let path = path.to_owned();
        move |source| CliError::Io { path, source }
    };
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(18) => {
            // EXDEV: `copytree` + `rmtree`.
            let status = std::process::Command::new("cp")
                .arg("-a")
                .arg(from)
                .arg(to)
                .status()
                .map_err(io(to))?;
            if !status.success() {
                return Err(CliError::CommandFailed(format!(
                    "failed to copy {} to {}",
                    from.display(),
                    to.display()
                )));
            }
            std::fs::remove_dir_all(from).map_err(io(from))
        }
        Err(e) => Err(io(from)(e)),
    }
}

/// `karat drop-site`.
pub async fn drop_site(opts: &GlobalOpts, args: DropSiteArgs) -> anyhow::Result<()> {
    crate::signals::install()?;
    let site = args.site.clone();
    crate::sites::check_site_name(&site)?;
    let site_dir = opts.sites.join(&site);
    if !site_dir.join("site_config.json").is_file() {
        return Err(CliError::IncorrectSitePath(site).into());
    }
    let conf = scheduled::fresh_conf(&opts.sites, &site)?;
    // The upstream root connection (`get_db`) uses TLS when asked to; here it is rejected (S-MISC-07), also with
    // `--force`.
    karat_db::refuse_tls(&conf).map_err(|e| CliError::Db(e.to_string()))?;
    let runner = SiteRunner::new(opts).await?;
    if !args.no_backup {
        println!("Taking backup of {site}");
        let result = backup(opts, &runner, &site, &conf).await;
        match result {
            Ok(()) => {}
            // Upstream goes on without a message.
            Err(err) if opts.force => {
                eprintln!("Warning: backup of {site}'s database failed, dropping it anyway: {err}");
            }
            Err(err) => {
                let messages = [
                    "=".repeat(80),
                    format!(
                        "Error: The operation has stopped because backup of {site}'s database failed."
                    ),
                    format!("Reason: {err}\n"),
                    "Fix the issue and try again.".to_owned(),
                    format!(
                        "Hint: Use 'bench drop-site {site} --force' to force the removal of {site}"
                    ),
                ];
                println!("{}", messages.join("\n"));
                crate::backup::exit_now(1);
            }
        }
    }
    println!("Dropping site database and user");
    let root = root_params(&conf, &args)?;
    let db_name = conf.db_name().unwrap_or_default().to_owned();
    let db_user = conf.db_user().unwrap_or(&db_name).to_owned();
    drop_user_and_database(&root, &db_name, &db_user)?;
    // Upstream does not delete the site's Redis cache (`<db>|*`); neither does Karat.
    let archived = match &args.archived_sites_path {
        Some(p) => p.clone(),
        None => {
            let sites_abs = std::path::absolute(&opts.sites).unwrap_or_else(|_| opts.sites.clone());
            sites_abs
                .parent()
                .map_or_else(|| PathBuf::from("archived"), Path::to_path_buf)
                .join("archived")
                .join("sites")
        }
    };
    std::fs::create_dir_all(&archived).map_err(|source| CliError::Io {
        path: archived.clone(),
        source,
    })?;
    let archived = std::fs::canonicalize(&archived).map_err(|source| CliError::Io {
        path: archived.clone(),
        source,
    })?;
    println!("Moving site to archive under {}", archived.display());
    let target = archive_target(&archived, &args.site);
    move_dir(&site_dir, &target)?;
    Ok(())
}

/// The backup step of `_drop_site` together with `print_summary()`.
async fn backup(
    opts: &GlobalOpts,
    runner: &SiteRunner,
    site: &str,
    conf: &karat_core::config::SiteConfig,
) -> Result<(), String> {
    let info = runner
        .run(site, |ctx| Box::pin(scheduled::site_info(ctx)))
        .await
        .map_err(|e| e.to_string())?;
    let version = scheduled::version_of(opts).map_err(|e| e.to_string())?;
    let tz = info.time_zone.clone();
    let job = scheduled::Job {
        args: BackupArgs {
            with_files: true,
            ignore_backup_conf: true,
            ..BackupArgs::default()
        },
        verbose: true,
        site: site.to_owned(),
        sites_dir: opts.sites.clone(),
        conf: conf.clone(),
        info,
        version,
        now_unix: runner.state().clock.now_utc().unix_timestamp(),
    };
    let done = scheduled::run_blocking(job)
        .await
        .map_err(|e| e.to_string())?;
    println!(
        "Backup Summary for {site} at {}",
        scheduled::now_str(runner.state().clock.as_ref(), &tz)
    );
    for line in done.summary_lines().map_err(|e| e.to_string())? {
        println!("{line}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{Cli, Command};
    use clap::Parser;

    #[test]
    fn drop_site_arguments() {
        let cli = Cli::try_parse_from([
            "karat",
            "drop-site",
            "s.localhost",
            "--root-password",
            "x",
            "--archived-sites-path",
            "/tmp/a",
            "--no-backup",
            "--force",
        ])
        .unwrap();
        assert!(cli.global.force);
        let Command::DropSite(a) = cli.command else {
            panic!("not drop-site");
        };
        assert_eq!(a.site, "s.localhost");
        assert_eq!(a.db_root_password.as_deref(), Some("x"));
        assert!(a.no_backup);
        assert_eq!(a.archived_sites_path, Some(PathBuf::from("/tmp/a")));
    }

    /// `move()`: a numeric suffix if an archive with the same name already exists.
    #[test]
    fn archive_target_with_number_suffix() {
        let dir = std::env::temp_dir().join(format!("karat-s22-arsip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(archive_target(&dir, "s"), dir.join("s"));
        std::fs::create_dir_all(dir.join("s")).unwrap();
        assert_eq!(archive_target(&dir, "s"), dir.join("s1"));
        std::fs::create_dir_all(dir.join("s1")).unwrap();
        assert_eq!(archive_target(&dir, "s"), dir.join("s2"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
