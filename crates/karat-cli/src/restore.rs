//! `karat restore` and `karat partial-restore` (FR-CLI-9, M5-D15, cli C3/C4; port of `frappe/commands/site.py:restore`
//! 160-231, `_restore` 234-330, `restore_backup` 333-384, `partial_restore` 387-447, `_is_encrypted`,
//! `_get_encryption_key`; `frappe/installer.py:_is_scheduler_enabled`, `_new_site`, `install_db`, `install_app`
//! (the "already installed" branch), `clear_site_locks`, `make_site_dirs`, `remove_missing_apps`, `extract_files`,
//! `is_downgrade`, `is_partial`, `partial_restore`, `validate_database_sql`; `frappe/database/mariadb/setup_db.py:
//! setup_database`, `bootstrap_database`, `import_db_from_sql`, `check_compatible_versions`, `get_root_connection`;
//! `frappe/database/db_manager.py:DbManager.restore_database`; `frappe/utils/backups.py:decrypt_backup`).
//!
//! Order of `restore`: the lock `locks/site_restore.lock` (1 second) and the two migrate locks, alternative paths,
//! refusal of leftovers of a decryption (DEV-91), detection of an OpenPGP packet + `gpg` decryption, `is_partial`,
//! `is_downgrade` (+ confirmation unless `--force`), `validate_database_sql`; then `_new_site`: `enable_scheduler` is
//! read from the site DB before the drop, `locks/` except the migrate locks is deleted, the site directories are
//! created, the `bench_new_site` lock, `setup_database` (root connection, host from `select user()`), the import
//! (`MultiGzDecoder` -> drop the sandbox line and `DEFINER` like the two upstream `sed`s -> stdin of the `mariadb`
//! binary), all Redis keys of the site are deleted (`frappe.cache.delete_keys("")`; Karat's keys
//! `karat:jobs:*`/`karat:sched:*`, which upstream are outside the site keyspace, stay), the `tabDefaultValue` check,
//! `remove_missing_apps`, helper tables with `IF NOT EXISTS`, `install_app` (`frappe.clear_cache()`; a backup without
//! `frappe` = D-4 S-CLI-07), `toggle_scheduler` + commit, L1 invalidation in other processes; tar extraction with
//! `--strip 2`. A site that is being served is also told before and after its old content is dropped and if its import
//! fails ([`announce`], [`import_served`]). From before the old DB is dropped until its content is complete again,
//! [`marker::begin_restore`] marks the site.
//!
//! `--db-name` and `--admin-password` are accepted and have no effect, as upstream (cli.md 6 item 7). Errors of
//! `_new_site` are printed and then exit 1 (`print(err); sys.exit(1)`).
//!
//! SIGINT/SIGTERM/SIGHUP ([`crate::signals`], G3E-3): the client/`gpg`/`tar` child is killed, the option file of DEV-51
//! is deleted, and an active decryption is cleaned up like the `finally` of `decrypt_backup` (the plaintext is deleted,
//! `<f>.gpg` goes back to `<f>`), then exit like click (`Aborted!`, 1) or 128 + the signal number.

use crate::backup::header::{Version, backup_version, is_partial, read_dump_header};
use crate::backup::{BackupError, exit_now, frappe_version, gpg_run};
use crate::install::{InstallOpts, install_app};
use crate::mariadb::{ClientCommand, DbParams, MariaDbError, Tool, run_sql, sql_str, which};
use crate::migrate::marker::{self, Restoring};
use crate::site_lock::{self, SiteLocks};
use crate::sites::{SiteRunner, get_site, get_sites};
use crate::{CliError, GlobalOpts};
use karat_core::config::ConfigError;
use karat_db::manager::ident;
use std::io::{BufRead, BufReader, ErrorKind, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

/// `filelock(name, timeout=1)`.
const LOCK_TIMEOUT: Duration = Duration::from_secs(1);

/// Options of `bench restore`. `--force` and `--verbose` are the same global options ([`GlobalOpts`]).
#[derive(clap::Args, Debug, Clone, Default)]
pub struct RestoreArgs {
    /// Database backup file (`.sql` or `.sql.gz`).
    pub sql_file_path: PathBuf,
    /// MariaDB root user (default `root`).
    #[arg(long, visible_alias = "mariadb-root-username")]
    pub db_root_username: Option<String>,
    /// Password root MariaDB.
    #[arg(long, visible_alias = "mariadb-root-password")]
    pub db_root_password: Option<String>,
    /// Accepted and ignored, as upstream (`frappe.conf.db_name` is used).
    #[arg(long)]
    pub db_name: Option<String>,
    /// Accepted, but has no effect for a Frappe backup (the Administrator password comes from the backup).
    #[arg(long)]
    pub admin_password: Option<String>,
    /// Install an app after the restore, after `install_apps` of the site config.
    #[arg(long)]
    pub install_app: Vec<String>,
    /// Tar of public files to restore.
    #[arg(long)]
    pub with_public_files: Option<PathBuf>,
    /// Tar of private files to restore.
    #[arg(long)]
    pub with_private_files: Option<PathBuf>,
    /// Backup encryption key.
    #[arg(long, env = "FRAPPE_BACKUP_ENCRYPTION_KEY")]
    pub encryption_key: Option<String>,
    /// Fail instead of asking for the encryption key.
    #[arg(long)]
    pub non_interactive: bool,
}

/// Options of `bench partial-restore`.
#[derive(clap::Args, Debug, Clone, Default)]
pub struct PartialRestoreArgs {
    /// Partial backup file.
    pub sql_file_path: PathBuf,
    /// Backup encryption key.
    #[arg(long, env = "FRAPPE_BACKUP_ENCRYPTION_KEY")]
    pub encryption_key: Option<String>,
    /// Fail instead of asking for the encryption key.
    #[arg(long)]
    pub non_interactive: bool,
}

/// How a command ends: exit with a code (the message is already printed) or a typed error. Also used by
/// `karat new-site`.
#[derive(Debug)]
pub(crate) enum Stop {
    Exit(i32),
    Err(String),
}

impl From<MariaDbError> for Stop {
    fn from(e: MariaDbError) -> Self {
        Stop::Err(e.to_string())
    }
}

impl From<CliError> for Stop {
    fn from(e: CliError) -> Self {
        Stop::Err(e.to_string())
    }
}

impl From<BackupError> for Stop {
    fn from(e: BackupError) -> Self {
        match e {
            BackupError::Exit(c) => Stop::Exit(c),
            other => Stop::Err(other.to_string()),
        }
    }
}

pub(crate) fn io_stop(path: &Path) -> impl FnOnce(std::io::Error) -> Stop + '_ {
    move |e| Stop::Err(format!("{}: {e}", path.display()))
}

/// A symmetrically encrypted OpenPGP packet at the start of the file (`gpg -c`): tag 3 in the old format
/// (`0x8c`-`0x8f`) or the new format (`0xc3`). Equivalent of `_is_encrypted` (`file <path>` contains `encrypted data`)
/// without the `file` binary.
pub fn is_encrypted(path: &Path) -> std::io::Result<bool> {
    let mut first = [0u8; 2];
    let mut f = std::fs::File::open(path)?;
    let n = f.read(&mut first)?;
    if n < 2 {
        return Ok(false);
    }
    Ok(matches!(first[0], 0x8c..=0x8f | 0xc3))
}

/// Lines dropped by the two `sed`s of `DbManager.restore_database`: `/\*M\{0,1\}!999999\\- enable the sandbox mode \*/`
/// and `/\*![0-9]* DEFINER=[^ ]* SQL SECURITY DEFINER \*/`.
pub fn drop_line(line: &[u8]) -> bool {
    if contains_sandbox(line) {
        return true;
    }
    let mut from = 0;
    while let Some(off) = find(&line[from..], b"/*!") {
        let mut i = from + off + 3;
        while i < line.len() && line[i].is_ascii_digit() {
            i += 1;
        }
        if line[i..].starts_with(b" DEFINER=") {
            let mut j = i + b" DEFINER=".len();
            while j < line.len() && line[j] != b' ' {
                j += 1;
            }
            if line[j..].starts_with(b" SQL SECURITY DEFINER */") {
                return true;
            }
        }
        from += off + 1;
    }
    false
}

/// Every occurrence of `!999999\- enable the sandbox mode */` preceded by `/*` or `/*M`.
fn contains_sandbox(line: &[u8]) -> bool {
    const SANDBOX: &[u8] = b"!999999\\- enable the sandbox mode */";
    let mut from = 0;
    while let Some(off) = find(&line[from..], SANDBOX) {
        let i = from + off;
        if line[..i].ends_with(b"/*") || line[..i].ends_with(b"/*M") {
            return true;
        }
        from = i + 1;
    }
    false
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Reader of the SQL content: `.gz` through `MultiGzDecoder` (two members: header + dump), otherwise as is (`cat`).
fn open_sql(path: &Path) -> std::io::Result<Box<dyn Read>> {
    let f = std::fs::File::open(path)?;
    if path.to_string_lossy().ends_with(".gz") {
        Ok(Box::new(flate2::read::MultiGzDecoder::new(BufReader::new(
            f,
        ))))
    } else {
        Ok(Box::new(f))
    }
}

/// `zgrep -m1 __Auth <path>` / `grep`: the substring anywhere in the decompressed content.
pub fn contains_auth(path: &Path) -> std::io::Result<bool> {
    const NEEDLE: &[u8] = b"__Auth";
    let mut r = open_sql(path)?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut carry: Vec<u8> = Vec::new();
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            return Ok(false);
        }
        carry.extend_from_slice(&buf[..n]);
        if find(&carry, NEEDLE).is_some() {
            return Ok(true);
        }
        let keep = carry.len().saturating_sub(NEEDLE.len() - 1);
        carry.drain(..keep);
    }
}

impl From<site_lock::Refused> for Stop {
    fn from(e: site_lock::Refused) -> Self {
        match e.error {
            ConfigError::Write { path, source } => io_stop(&path)(source),
            _ => Stop::Err(e.to_string()),
        }
    }
}

/// Python's `str.rstrip(".gz")` (a set of characters).
fn rstrip_chars<'a>(s: &'a str, chars: &str) -> &'a str {
    s.trim_end_matches(|c| chars.contains(c))
}

/// `<f>.gpg`: name of the encrypted backup `<f>` while it is being decrypted.
fn encrypted_path(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.gpg", path.display()))
}

/// DEV-91: a `<f>.gpg` next to `<f>` can be the original backup left by a decryption that died suddenly, with `<f>`
/// its incomplete result. Upstream overwrites it.
fn refuse_leftover(path: &Path) -> Result<(), Stop> {
    let gpg = encrypted_path(path);
    match std::fs::symlink_metadata(&gpg) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io_stop(&gpg)(e)),
        Ok(_) => Err(Stop::Err(format!(
            "{gpg} already exists next to {path}, so restore stopped before changing anything. If {gpg} is the original \
             backup left behind by an interrupted decryption: move {path} away, then rename {gpg} to {path}. If \
             not: move {gpg} away.",
            gpg = gpg.display(),
            path = path.display()
        ))),
    }
}

/// `decrypt_backup(file_path, passphrase)`: `<f>` -> `<f>.gpg`, `gpg -o <f> -d <f>.gpg`; on drop or on a signal
/// ([`crate::signals::guarded`], G3E-3) [`restore_encrypted`] runs. The rename and the registration of the cleaner
/// happen under the same lock, so a signal cannot leave `<f>.gpg` without a cleaner.
#[derive(Debug)]
struct Decrypted {
    _guard: crate::signals::Guard,
}

impl Decrypted {
    fn new(path: &Path, passphrase: &str) -> Result<Decrypted, Stop> {
        let Some(gpg) = which("gpg") else {
            println!("Please install `gpg` and ensure its available in your PATH");
            return Err(Stop::Exit(1));
        };
        let gpg_path = encrypted_path(path);
        let (p, g) = (path.to_owned(), gpg_path.clone());
        let ((), guard) = crate::signals::guarded(
            || {
                refuse_leftover(path)?;
                std::fs::rename(path, &gpg_path).map_err(io_stop(path))
            },
            move || restore_encrypted(&p, &g),
        )?;
        let dec = Decrypted { _guard: guard };
        gpg_run(
            &gpg,
            passphrase,
            &[
                "-o".as_ref(),
                path.as_os_str(),
                "-d".as_ref(),
                gpg_path.as_os_str(),
            ],
        )?;
        Ok(dec)
    }
}

/// The `finally` block of `decrypt_backup`: if `<f>.gpg` exists, the decrypted file (and `<f>` without the `.gz`
/// suffix) is deleted and then `<f>.gpg` goes back to `<f>`.
fn restore_encrypted(path: &Path, gpg_path: &Path) {
    if gpg_path.exists() {
        let _ = std::fs::remove_file(path);
        let stripped = PathBuf::from(rstrip_chars(&path.to_string_lossy(), ".gz"));
        let _ = std::fs::remove_file(stripped);
        let _ = std::fs::rename(gpg_path, path);
    }
}

/// `sys.__stdin__.isatty()` and not `CI`/`--non-interactive`.
fn may_prompt(non_interactive: bool) -> bool {
    !non_interactive && std::env::var_os("CI").is_none() && std::io::stdin().is_terminal()
}

/// `_get_encryption_key(provided_key, non_interactive)`.
fn get_encryption_key(
    provided: Option<&str>,
    conf: &karat_core::config::SiteConfig,
    non_interactive: bool,
) -> Result<String, Stop> {
    if let Some(k) = provided.filter(|k| !k.is_empty()) {
        println!("Encrypted backup file detected. Decrypting using provided key.");
        return Ok(k.to_owned());
    }
    if let Some(k) = conf
        .str(crate::backup::BACKUP_ENCRYPTION_CONFIG_KEY)
        .filter(|k| !k.is_empty())
    {
        println!("Encrypted backup file detected. Decrypting using site config.");
        return Ok(k.to_owned());
    }
    if may_prompt(non_interactive) {
        println!("Encryption key is required to decrypt the backup file.");
        if let Ok(k) = rpassword::prompt_password("Enter encryption key: ")
            && !k.is_empty()
        {
            return Ok(k);
        }
    }
    println!("Encryption key is required to decrypt the backup file.");
    Err(Stop::Exit(1))
}

/// Context of one site.
struct SiteCtx<'a> {
    opts: &'a GlobalOpts,
    site: String,
    site_dir: PathBuf,
    conf: karat_core::config::SiteConfig,
}

impl<'a> SiteCtx<'a> {
    fn new(opts: &'a GlobalOpts, site: &str) -> Result<SiteCtx<'a>, Stop> {
        let conf =
            karat_core::config::site_config(&opts.sites, Some(site)).map_err(|e| match e {
                karat_core::config::ConfigError::IncorrectSitePath(s) => {
                    Stop::Err(CliError::IncorrectSitePath(s).to_string())
                }
                other => Stop::Err(other.to_string()),
            })?;
        // Before the old DB is dropped: the site pool would reject this config afterwards, or the DB user would be
        // created without a password.
        crate::newsite::database::check_conf(&conf)?;
        let site_dir =
            std::path::absolute(opts.sites.join(site)).unwrap_or_else(|_| opts.sites.join(site));
        Ok(SiteCtx {
            opts,
            site: site.to_owned(),
            site_dir,
            conf,
        })
    }

    fn db_name(&self) -> &str {
        self.conf.db_name().unwrap_or_default()
    }

    fn params(&self) -> DbParams {
        DbParams::for_site(&self.conf)
    }
}

/// `_restore`: the alternative paths `<site>/private/backups/<p>` and then `../<p>` (relative to the sites directory,
/// the bench cwd).
fn resolve_path(sc: &SiteCtx<'_>, given: &Path) -> Result<PathBuf, Stop> {
    if given.exists() {
        return Ok(std::path::absolute(given).unwrap_or_else(|_| given.to_owned()));
    }
    let shown = given.display();
    println!("File {shown} not found. Trying to check in alternative directories.");
    for dir in [
        sc.site_dir.join("private").join("backups"),
        sc.opts.sites.join(".."),
    ] {
        let p = dir.join(given);
        if p.exists() {
            let p = std::fs::canonicalize(&p).unwrap_or(p);
            println!("File {} found.", p.display());
            return Ok(p);
        }
    }
    println!("File {shown} not found.");
    Err(Stop::Exit(1))
}

/// `get_bench_relative_path(file_path)`: exists -> absolute; does not exist -> `<sites>/../<p>`.
fn bench_path(opts: &GlobalOpts, p: &Path) -> PathBuf {
    let full = if p.exists() {
        p.to_owned()
    } else {
        opts.sites.join("..").join(p)
    };
    std::path::absolute(&full).unwrap_or(full)
}

/// [`bench_path`]; does not exist -> `Invalid path <p>` exit 1.
fn bench_relative(opts: &GlobalOpts, p: &Path) -> Result<PathBuf, Stop> {
    let full = bench_path(opts, p);
    if !full.exists() {
        println!("Invalid path {}", p.display());
        return Err(Stop::Exit(1));
    }
    Ok(full)
}

/// `click.confirm(warn_message, abort=True)`: `y`/`yes` goes on, anything else is `Aborted!` exit 1.
fn confirm(message: &str) -> Result<(), Stop> {
    print!("{message} [y/N]: ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let read = std::io::stdin().lock().read_line(&mut line).unwrap_or(0);
    let answer = line.trim().to_ascii_lowercase();
    if read > 0 && (answer == "y" || answer == "yes") {
        return Ok(());
    }
    if read == 0 {
        println!();
    }
    println!("Aborted!");
    Err(Stop::Exit(1))
}

/// The validation part of `restore_backup` (before the DB is touched).
fn validate(sql: &Path, force: bool, current: &str) -> Result<(), Stop> {
    let header = read_dump_header(sql).map_err(io_stop(sql))?;
    if is_partial(&header) {
        println!(
            "Partial Backup file detected. You cannot use a partial file to restore a Frappe site."
        );
        println!("Use `bench partial-restore` to restore a partial backup to an existing site.");
        return Err(Stop::Exit(1));
    }
    if let (Some(backup), Some(cur)) = (backup_version(&header), Version::parse(current))
        && backup > cur
    {
        println!("Your site is currently on Frappe {cur} and your backup is {backup}.");
        if !force {
            confirm(
                "This is not recommended and may lead to unexpected behaviour. Do you want to continue anyway?",
            )?;
        }
    }
    // `validate_database_sql(path, _raise=not force)`.
    let size = std::fs::metadata(sql).map_err(io_stop(sql))?.len();
    let error = if size == 0 {
        Some(format!("{} is an empty file!", sql.display()))
    } else if !contains_auth(sql).map_err(io_stop(sql))? {
        Some("Table `__Auth` not found in file.".to_owned())
    } else {
        None
    };
    if let Some(msg) = error {
        println!("{msg}");
        if !force {
            eprintln!("frappe.exceptions.InvalidDatabaseFile");
            return Err(Stop::Exit(1));
        }
    }
    Ok(())
}

/// `_is_scheduler_enabled(site)`: `System Settings.enable_scheduler` of the site DB before the restore; any error ->
/// False.
fn scheduler_enabled_before(sc: &SiteCtx<'_>) -> bool {
    let sql = "select value from tabSingles where doctype = 'System Settings' and field = 'enable_scheduler';\n";
    run_sql(&sc.params(), Some(sc.db_name()), sql)
        .ok()
        .and_then(|out| out.lines().next().map(|v| v.trim().to_owned()))
        .is_some_and(|v| karat_core::cast::cint_sbool(Some(&v)) != 0)
}

/// `get_root_connection()`: user `--db-root-username` -> `mariadb_root_login`/`root_login` -> prompt TTY -> `root`;
/// password `--db-root-password` -> `mariadb_root_password`/`root_password` -> `getpass`.
fn root_params(sc: &SiteCtx<'_>, args: &RestoreArgs) -> Result<DbParams, Stop> {
    let conf_str = |k: &str| sc.conf.str(k).filter(|s| !s.is_empty()).map(str::to_owned);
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
        None => crate::admin::getpass::getpass("MySQL root password: ")
            .map_err(|e| Stop::Err(format!("MySQL root password: {e}")))?,
    };
    Ok(DbParams {
        user,
        password: Some(password),
        ..DbParams::server(&sc.conf)
    })
}

/// Number of tables in the DB `db_name`, as the client prints it.
fn count_tables(root: &DbParams, db_name: &str) -> Result<String, MariaDbError> {
    let schema = sql_str(db_name);
    let sql =
        format!("select count(*) from information_schema.tables where table_schema = {schema};\n");
    run_sql(root, None, &sql)
}

/// `setup_database(force=True, verbose)`. `restoring` is recorded and announced after the root credentials have proven
/// good and before the old DB is dropped: only an announcement makes a gate answer of "open" stale.
async fn setup_database(
    runner: &SiteRunner,
    sc: &SiteCtx<'_>,
    root: &DbParams,
    restoring: &Restoring,
    verbose: bool,
) -> Result<(), Stop> {
    let db_user = sc.params().user;
    let db_name = sc.db_name().to_owned();
    let who = run_sql(root, None, "select user();\n")?;
    let host = who
        .lines()
        .next()
        .and_then(|l| l.trim().split_once('@'))
        .map(|(_, h)| h.to_owned())
        .unwrap_or_else(|| "%".to_owned());
    let password = sc.conf.db_password().filter(|p| !p.is_empty());
    let predicate = password.map_or_else(String::new, |p| format!(" IDENTIFIED BY {}", sql_str(p)));
    let account = format!("{}@{}", sql_str(&db_user), sql_str(&host));
    run_sql(
        root,
        None,
        &format!("CREATE USER IF NOT EXISTS {account}{predicate};\n"),
    )?;
    if verbose {
        println!("Created or updated user {db_user}");
    }
    let tables = count_tables(root, &db_name)?;
    let repeated = marker::restoring(&sc.site_dir)?.is_some();
    marker::begin_restore(&sc.site_dir, restoring)?;
    announce(runner, &sc.site).await;
    let db = ident(&db_name);
    if let Err(e) = run_sql(root, None, &format!("DROP DATABASE IF EXISTS {db};\n")) {
        // The marker of this run is only removed if the old DB is proven untouched. A client that died or was cut off
        // does not prove it: the server may still be running the DROP.
        let refused =
            matches!(&e, MariaDbError::Failed { stderr, .. } if stderr.contains("ERROR 1"));
        if refused
            && !repeated
            && count_tables(root, &db_name).is_ok_and(|now| now == tables)
            && marker::finish_restore(&sc.site_dir).is_ok()
        {
            announce(runner, &sc.site).await;
        }
        return Err(e.into());
    }
    run_sql(
        root,
        None,
        &format!("CREATE DATABASE {db} CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;\n"),
    )?;
    if verbose {
        println!("Created database {db_name}");
    }
    let perms = if sc.conf.truthy("rds_db") {
        "SELECT, INSERT, UPDATE, DELETE, CREATE, DROP, INDEX, ALTER, CREATE TEMPORARY TABLES, CREATE VIEW, EVENT, \
         TRIGGER, SHOW VIEW, CREATE ROUTINE, ALTER ROUTINE, EXECUTE, LOCK TABLES"
    } else {
        "ALL PRIVILEGES"
    };
    run_sql(
        root,
        None,
        &format!("GRANT {perms} ON {db}.* TO {account};\nFLUSH PRIVILEGES;\n"),
    )?;
    if verbose {
        println!("Granted privileges to user {db_user} and database {db_name}");
    }
    Ok(())
}

/// `check_compatible_versions()`.
fn check_compatible_versions(sc: &SiteCtx<'_>) {
    let version =
        run_sql(&sc.params(), Some(sc.db_name()), "select version();\n").unwrap_or_default();
    let version = version.lines().next().unwrap_or_default();
    if let Some(warning) = crate::newsite::database::version_warning(version) {
        println!("{warning}");
    }
}

/// `import_db_from_sql` -> `DbManager.restore_database` without `delete_keys` (the caller clears the cache): the
/// decompressed SQL is filtered line by line and streamed to the stdin of the client binary (non-dump `get_command`
/// arguments).
fn import_sql(sc: &SiteCtx<'_>, sql: &Path, verbose: bool) -> Result<(), Stop> {
    if verbose {
        println!("Starting database import...");
    }
    let cmd = ClientCommand::new(
        Tool::Client,
        &sc.params(),
        sc.db_name(),
        &[],
        "restore the database",
    )?;
    let mut command = cmd.command(false);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = crate::signals::spawn(&mut command)
        .map_err(|e| Stop::Err(format!("{}: {e}", cmd.bin.display())))?;
    let readers: Vec<_> = [
        child
            .stdout
            .take()
            .map(|o| Box::new(o) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|o| Box::new(o) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .map(|r| {
        std::thread::spawn(move || {
            let mut s = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut s);
            }
            s
        })
    })
    .collect();
    let fed = match (open_sql(sql), child.stdin.take()) {
        (Ok(r), Some(stdin)) => feed(r, stdin),
        (Err(e), _) => Err(e),
        (_, None) => Ok(()),
    };
    let status = child
        .wait()
        .map_err(|e| Stop::Err(format!("{}: {e}", cmd.bin.display())))?;
    let mut outs = readers
        .into_iter()
        .map(|t| t.join().unwrap_or_default())
        .map(|b| String::from_utf8_lossy(&b).trim().to_owned());
    let out = outs.next().unwrap_or_default();
    let err = outs.next().unwrap_or_default();
    if verbose || !status.success() {
        if !err.is_empty() {
            println!("{err}");
        }
        if !out.is_empty() {
            println!("{out}");
        }
    }
    if !status.success() {
        return Err(Stop::Err(format!("('Command failed', {out:?}, {err:?})")));
    }
    fed.map_err(|e| Stop::Err(format!("{}: {e}", sql.display())))?;
    if verbose {
        println!("Imported from database {}", sql.display());
    }
    Ok(())
}

/// Copies the lines of `r` to `w` except those of [`drop_line`].
fn feed(r: Box<dyn Read>, w: impl Write) -> std::io::Result<()> {
    let mut r = BufReader::with_capacity(1 << 20, r);
    let mut w = std::io::BufWriter::with_capacity(1 << 20, w);
    let mut line = Vec::new();
    loop {
        line.clear();
        if r.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if !drop_line(&line) {
            w.write_all(&line)?;
        }
    }
    w.flush()
}

/// `frappe.cache.delete_keys("")` after the import: all `<db>|*` keys except Karat's keys outside the upstream site
/// keyspace (`karat:jobs:*`, `karat:sched:*`), then L1 of all kinds is dropped in all processes (the equivalent of
/// invalidating `client_cache` through `CLIENT TRACKING`). The scheduler slot keys `<db>|karat:sched:slot:*` in the
/// queue Redis are dropped too (G3D-1, K-M5-53): the restored `last_execution` makes the stored slots stale, and
/// upstream has no slot memory (`ScheduledJobType.enqueue` only does `is_event_due()` and `is_job_in_queue()`). The
/// lease and queues stay.
pub(crate) async fn purge_site_cache(runner: &SiteRunner, site: &str) -> Result<(), Stop> {
    let s = runner
        .state()
        .sites
        .get(site)
        .await
        .map_err(|e| Stop::Err(e.to_string()))?;
    s.cache
        .delete_pattern_keep("*", karat_core::cache::KARAT_RESERVED_KEYS)
        .await
        .map_err(|e| Stop::Err(e.to_string()))?;
    let sched = karat_jobs::scheduler::SchedRedis::new(
        karat_jobs::queue::RedisClients::default().get(karat_jobs::queue::redis_queue_url(&s)),
        s.cache.db_name(),
    );
    // The slot guard already ignores slots whose job ended before the DB state was read, so an unreachable queue Redis
    // is only logged to stderr here (the DB restore is done; upstream does not touch `redis_queue`, so stdout stays the
    // same as `bench restore`).
    if let Err(e) = sched.purge_slots().await {
        eprintln!(
            "Warning: scheduler slot keys {} not purged: {e}",
            karat_jobs::scheduler::slot_pattern(s.cache.db_name())
        );
    }
    s.epochs.bump(karat_core::CacheKind::All);
    s.cache
        .publish_invalidate(&karat_core::cache::Invalidation::new(
            karat_core::CacheKind::All,
        ))
        .await
        .map_err(|e| Stop::Err(e.to_string()))?;
    Ok(())
}

/// L1 of every process that serves the site is dropped, without touching Redis keys; the site config is read again too
/// (`karat_db::Sites::get`).
pub(crate) async fn invalidate(runner: &SiteRunner, site: &str) -> Result<(), String> {
    let s = runner
        .state()
        .sites
        .get(site)
        .await
        .map_err(|e| e.to_string())?;
    s.epochs.bump(karat_core::CacheKind::All);
    s.cache
        .publish_invalidate(&karat_core::cache::Invalidation::new(
            karat_core::CacheKind::All,
        ))
        .await
        .map_err(|e| e.to_string())
}

/// An [`invalidate`] whose error is only logged, because it does not change the result of the command. Before the DB is
/// replaced: without this the old site gate (DEV-72), hooks, and meta stay in use on top of DB content that is being
/// replaced.
pub(crate) async fn announce(runner: &SiteRunner, site: &str) {
    if let Err(e) = invalidate(runner, site).await {
        tracing::warn!(site, error = %e, "site cache invalidation was not sent");
    }
}

/// [`import_sql`]; an import that stops halfway has already changed the DB, so the site cache is dropped anyway.
async fn import_served(
    runner: &SiteRunner,
    sc: &SiteCtx<'_>,
    sql: &Path,
    verbose: bool,
) -> Result<(), Stop> {
    let imported = import_sql(sc, sql, verbose);
    if imported.is_err()
        && let Err(Stop::Err(e)) = purge_site_cache(runner, &sc.site).await
    {
        // The import error is still the one reported.
        tracing::warn!(site = %sc.site, error = %e, "site cache not cleared after a failed import");
    }
    imported
}

/// Helper tables of `install_db` (`create_auth_table`, `create_global_search_table`, `create_user_settings_table`;
/// `create_sequence_table` is a no-op on MariaDB).
pub(crate) const AUX_TABLES_SQL: &str = "create table if not exists `__Auth` (
`doctype` VARCHAR(140) NOT NULL,
`name` VARCHAR(255) NOT NULL,
`fieldname` VARCHAR(140) NOT NULL,
`password` TEXT NOT NULL,
`encrypted` TINYINT NOT NULL DEFAULT 0,
PRIMARY KEY (`doctype`, `name`, `fieldname`)
) ENGINE=InnoDB ROW_FORMAT=DYNAMIC CHARACTER SET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
create table if not exists __global_search(
doctype varchar(100),
name varchar(140),
title varchar(140),
content text,
fulltext(content),
route varchar(140),
published TINYINT not null default 0,
unique `doctype_name` (doctype, name))
COLLATE=utf8mb4_unicode_ci
ENGINE=MyISAM
CHARACTER SET=utf8mb4;
create table if not exists __UserSettings (
`user` VARCHAR(180) NOT NULL,
`doctype` VARCHAR(180) NOT NULL,
`data` TEXT,
UNIQUE(user, doctype)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
";

/// Apps that `remove_missing_apps` drops if they cannot be imported (Karat has neither of them).
const MISSING_APPS: [&str; 2] = ["frappe_subscription", "shopping_cart"];

/// Result of [`post_import`].
struct Imported {
    /// Installed apps that are not in this binary: their site will not be served (DEV-72).
    missing: Vec<String>,
    /// Requested apps (`--install-app`, `install_apps` in the config) that were not installed because `missing` is not
    /// empty: installing an app reads the hooks of all installed apps.
    skipped: Vec<String>,
}

/// The DB work after the import in one `Ctx` (commit at the end): `remove_missing_apps`, `install_app` (a backup
/// without `frappe` = D-4 S-CLI-07), `toggle_scheduler`, `frappe.clear_cache()`.
async fn post_import(
    runner: &SiteRunner,
    site: &str,
    apps: Vec<String>,
    enable_scheduler: bool,
    verbose: bool,
) -> Result<Imported, CliError> {
    runner
        .run(site, move |ctx| {
            Box::pin(async move {
                let raw = karat_db::globals::get_global(&mut ctx.db, "installed_apps")
                    .await
                    .map_err(karat_core::FrappeError::internal)?
                    .unwrap_or_else(|| "[]".to_owned());
                let mut list = karat_core::json::orjson_loads(&raw).map_err(|e| {
                    karat_core::FrappeError::new(karat_core::ExcType::ValidationError, e)
                })?;
                let mut installed: Vec<String> = list
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                if MISSING_APPS
                    .iter()
                    .any(|m| installed.iter().any(|a| a == m))
                {
                    if let Some(arr) = list.as_array_mut() {
                        arr.retain(|v| !v.as_str().is_some_and(|s| MISSING_APPS.contains(&s)));
                    }
                    installed.retain(|a| !MISSING_APPS.contains(&a.as_str()));
                    let text = karat_core::json::py_json_dumps(&list);
                    karat_doc::defaults::set_default(
                        ctx,
                        "installed_apps",
                        &karat_core::Value::from(text.as_str()),
                        "__global",
                        None,
                    )
                    .await?;
                }
                // STUB S-CLI-07: in Karat the initial data of frappe comes from the seed, which cannot be written on
                // top of backup content.
                if !installed.iter().any(|a| a == "frappe") {
                    return Err(karat_core::FrappeError::not_implemented(
                        "install_app frappe during restore",
                    ));
                }
                let paths = crate::install::server_paths(ctx)?;
                let missing = crate::serve_versions::missing_apps(&paths.apps, &installed);
                let mut skipped = Vec::new();
                // `_new_site` (113): `set_as_patched=not source_sql`, `force=False`.
                let install = InstallOpts {
                    verbose,
                    set_as_patched: false,
                    force: false,
                };
                for app in apps {
                    if missing.contains(&app) || skipped.contains(&app) {
                        continue;
                    }
                    if !missing.is_empty() && !installed.contains(&app) {
                        skipped.push(app);
                        continue;
                    }
                    install_app(ctx, &app, &install).await?;
                }
                crate::scheduler_cmd::toggle_scheduler(ctx, enable_scheduler).await?;
                karat_meta::cache::clear_site_cache(ctx)
                    .await
                    .map_err(karat_core::FrappeError::internal)?;
                Ok(Imported { missing, skipped })
            })
        })
        .await
}

/// `os.path.normpath` for absolute paths (lexical: `.` is dropped, `..` cuts one component, never past the root).
fn normpath(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if out.parent().is_some() {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// `shutil._samefile(src, dst)`: `os.path.samefile` (stat follows symlinks, same `st_dev` and `st_ino`); stat error
/// -> not the same file.
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

/// `extract_files(site, tar)`: copies the tar to the site directory, runs `tar xvf <tar> --strip 2` (`.tgz`: `zxvf`)
/// with the site directory as cwd, then deletes the copy (on an error the copy stays, as upstream). The copy goes
/// through `shutil.copy2(abspath(tar), abs_site_path)`: if the tar already is the same file as `<site>/<name>`,
/// `copyfile` raises `SameFileError` (`'<src>' and '<dst>' are the same file`, `repr`) before it touches the file
/// (G3E-2; `std::fs::copy` would truncate the tar to 0 bytes). The `tar` child is registered in [`crate::signals`].
fn extract_files(site_dir: &Path, tar: &Path) -> Result<(), Stop> {
    let name = tar
        .file_name()
        .ok_or_else(|| Stop::Err(format!("{}: not a file", tar.display())))?;
    let copy = site_dir.join(name);
    if same_file(tar, &copy) {
        let src = normpath(&std::path::absolute(tar).unwrap_or_else(|_| tar.to_owned()));
        let dst = normpath(site_dir).join(name);
        return Err(Stop::Err(format!(
            "{} and {} are the same file",
            karat_core::pyrepr::py_repr_str(&src.to_string_lossy()),
            karat_core::pyrepr::py_repr_str(&dst.to_string_lossy())
        )));
    }
    std::fs::copy(tar, &copy).map_err(io_stop(&copy))?;
    let flags = match copy.to_string_lossy() {
        s if s.ends_with(".tar") => Some("xvf"),
        s if s.ends_with(".tgz") => Some("zxvf"),
        _ => None,
    };
    if let Some(flags) = flags {
        let out = crate::signals::output(
            std::process::Command::new("tar")
                .arg(flags)
                .arg(&copy)
                .args(["--strip", "2"])
                .current_dir(site_dir),
            None,
        )
        .map_err(|e| Stop::Err(format!("tar: {e}")))?;
        if !out.status.success() {
            return Err(Stop::Err(format!(
                "Command '['tar', '{flags}', '{}', '--strip', '2']' returned non-zero exit status {}.\n{}",
                copy.display(),
                out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
    }
    std::fs::remove_file(&copy).map_err(io_stop(&copy))
}

/// The tar steps of `--with-public-files`/`--with-private-files` (decrypted if encrypted and there is a key).
fn restore_files(sc: &SiteCtx<'_>, tar: &Path, key: Option<&str>) -> Result<(), Stop> {
    let tar = bench_relative(sc.opts, tar)?;
    match key {
        Some(k) if is_encrypted(&tar).map_err(io_stop(&tar))? => {
            let _dec = Decrypted::new(&tar, k)?;
            extract_files(&sc.site_dir, &tar)
        }
        _ => extract_files(&sc.site_dir, &tar),
    }
}

/// `_new_site(...)` for restore: all steps after the validation. The result is `false` if a requested app was not
/// installed. An interrupted restore empties the DB, so its retry uses the `enable_scheduler` value that the first run
/// recorded.
async fn new_site(
    sc: &SiteCtx<'_>,
    args: &RestoreArgs,
    sql: &Path,
    verbose: bool,
) -> Result<bool, Stop> {
    let enable_scheduler = match marker::restoring(&sc.site_dir)? {
        Some(restoring) => restoring.enable_scheduler,
        None => scheduler_enabled_before(sc),
    };
    crate::newsite::make_site_dirs(&sc.site_dir)?;
    let root = root_params(sc, args)?;
    let tar = |file: &Option<PathBuf>| file.as_ref().map(|file| bench_path(sc.opts, file));
    let restoring = Restoring {
        dump: std::path::absolute(sql).map_err(io_stop(sql))?,
        public_files: tar(&args.with_public_files),
        private_files: tar(&args.with_private_files),
        install_app: args.install_app.clone(),
        enable_scheduler,
    };
    let runner = SiteRunner::new(sc.opts).await?;
    setup_database(&runner, sc, &root, &restoring, verbose).await?;
    // Once more: hooks, meta, and installed apps may have been cached again from the old DB before it was dropped.
    announce(&runner, &sc.site).await;
    check_compatible_versions(sc);
    import_served(&runner, sc, sql, verbose).await?;
    purge_site_cache(&runner, &sc.site).await?;
    let tables = run_sql(
        &sc.params(),
        Some(sc.db_name()),
        "select table_name from information_schema.tables where table_schema = database() and table_name = 'tabDefaultValue';\n",
    )?;
    if tables.trim().is_empty() {
        println!(
            "Table 'tabDefaultValue' missing in the restored site. This happens when the backup fails to restore. \
             Please check that the file is valid\nDo go through the above output to check the exact error message \
             from MariaDB"
        );
        return Err(Stop::Exit(1));
    }
    run_sql(&sc.params(), Some(sc.db_name()), AUX_TABLES_SQL)?;
    let mut apps = vec!["frappe".to_owned()];
    if let Some(list) = sc.conf.get("install_apps").and_then(|v| v.as_array()) {
        apps.extend(list.iter().filter_map(|v| v.as_str().map(str::to_owned)));
    }
    apps.extend(args.install_app.iter().cloned());
    let imported = post_import(&runner, &sc.site, apps, enable_scheduler, verbose).await?;
    for app in &imported.missing {
        eprintln!(
            "App {app} from the backup is not in this binary, so site {0} is not served yet (503). Run a binary that \
             contains it, or remove it with `karat --site {0} remove-from-installed-apps {app}`",
            sc.site
        );
    }
    if !imported.skipped.is_empty() {
        eprintln!(
            "Requested apps not installed yet: {0}. First resolve the unknown apps above, then run \
             `karat --site {1} install-app {0}`",
            imported.skipped.join(" "),
            sc.site
        );
    }
    print_scheduler_status(&sc.conf, &sc.site, enable_scheduler);
    marker::finish_restore(&sc.site_dir)?;
    announce(&runner, &sc.site).await;
    Ok(imported.skipped.is_empty())
}

/// The last line of `_new_site`: `is_scheduler_disabled()` (the reason through `cprint` only in a terminal).
pub(crate) fn print_scheduler_status(
    conf: &karat_core::config::SiteConfig,
    site: &str,
    enable_scheduler: bool,
) {
    let disabled = conf.truthy("disable_scheduler") || !enable_scheduler;
    if disabled && std::io::stdout().is_terminal() {
        if conf.truthy("disable_scheduler") {
            println!("{site}: frappe.conf.disable_scheduler is SET");
        } else {
            println!("{site}: SystemSettings.enable_scheduler is UNSET");
        }
    }
    println!(
        "*** Scheduler is {} ***",
        if disabled { "disabled" } else { "enabled" }
    );
}

/// `karat restore`.
pub async fn restore(opts: &GlobalOpts, args: RestoreArgs) -> anyhow::Result<()> {
    crate::signals::install()?;
    match restore_inner(opts, &args).await {
        Ok(()) => Ok(()),
        Err(Stop::Exit(code)) => exit_now(code),
        Err(Stop::Err(msg)) => {
            println!("{msg}");
            exit_now(1)
        }
    }
}

async fn restore_inner(opts: &GlobalOpts, args: &RestoreArgs) -> Result<(), Stop> {
    let sites = get_sites(opts)?;
    let site = get_site(&sites)?.to_owned();
    let sc = SiteCtx::new(opts, &site)?;
    let _locks = SiteLocks::from(&sc.site_dir, site_lock::RESTORE, LOCK_TIMEOUT)?;
    let verbose = opts.verbose;
    let force = opts.force;
    let current = frappe_version(&crate::app_config::app_files(opts))?;
    let sql = resolve_path(&sc, &args.sql_file_path)?;
    refuse_leftover(&sql)?;
    for tar in [&args.with_public_files, &args.with_private_files]
        .into_iter()
        .flatten()
    {
        refuse_leftover(&bench_path(opts, tar))?;
    }
    let mut key = args.encryption_key.clone();
    let complete = if is_encrypted(&sql).map_err(io_stop(&sql))? {
        let k = get_encryption_key(key.as_deref(), &sc.conf, args.non_interactive)?;
        key = Some(k.clone());
        let _dec = Decrypted::new(&sql, &k)?;
        if !sql.exists() {
            println!("Decryption failed. Please provide a valid key and try again.");
            return Err(Stop::Exit(1));
        }
        validate(&sql, force, &current)?;
        new_site(&sc, args, &sql, verbose).await?
    } else {
        validate(&sql, force, &current)?;
        new_site(&sc, args, &sql, verbose).await?
    };
    if let Some(tar) = &args.with_public_files {
        restore_files(&sc, tar, key.as_deref())?;
    }
    if let Some(tar) = &args.with_private_files {
        restore_files(&sc, tar, key.as_deref())?;
    }
    let with_files = args.with_public_files.is_some() || args.with_private_files.is_some();
    println!(
        "Site {site} has been restored{}",
        if with_files { " with files" } else { "" }
    );
    if complete {
        let runner = SiteRunner::new(opts).await?;
        crate::migrate::all_sites::after_replace(&runner, &site).await?;
        Ok(())
    } else {
        // The DB and its files are restored, but the requested installation was not done.
        Err(Stop::Exit(1))
    }
}

/// `karat partial-restore`.
pub async fn partial_restore(opts: &GlobalOpts, args: PartialRestoreArgs) -> anyhow::Result<()> {
    crate::signals::install()?;
    match partial_inner(opts, &args).await {
        Ok(()) => Ok(()),
        Err(Stop::Exit(code)) => exit_now(code),
        Err(Stop::Err(msg)) => {
            println!("{msg}");
            exit_now(1)
        }
    }
}

async fn partial_inner(opts: &GlobalOpts, args: &PartialRestoreArgs) -> Result<(), Stop> {
    let sql = &args.sql_file_path;
    if !sql.exists() {
        println!("Invalid path {}", sql.display());
        return Err(Stop::Exit(1));
    }
    let sql = std::path::absolute(sql).unwrap_or_else(|_| sql.clone());
    refuse_leftover(&sql)?;
    let sites = get_sites(opts)?;
    let site = get_site(&sites)?.to_owned();
    let sc = SiteCtx::new(opts, &site)?;
    let verbose = opts.verbose;
    let runner = SiteRunner::new(opts).await?;
    // `frappe.connect()`.
    runner.run(&site, |_| Box::pin(async { Ok(()) })).await?;
    let full = || {
        println!("Full backup file detected. Use `bench restore` to restore a Frappe Site.");
        Stop::Exit(1)
    };
    if is_encrypted(&sql).map_err(io_stop(&sql))? {
        let k = get_encryption_key(
            args.encryption_key.as_deref(),
            &sc.conf,
            args.non_interactive,
        )?;
        let _dec = Decrypted::new(&sql, &k)?;
        if !sql.exists() {
            println!("Decryption failed. Please provide a valid key and try again.");
            return Err(Stop::Exit(1));
        }
        if !is_partial(&read_dump_header(&sql).map_err(io_stop(&sql))?) {
            return Err(full());
        }
        import_served(&runner, &sc, &sql, verbose).await?;
    } else {
        if !is_partial(&read_dump_header(&sql).map_err(io_stop(&sql))?) {
            return Err(full());
        }
        import_served(&runner, &sc, &sql, verbose).await?;
    }
    purge_site_cache(&runner, &site).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// The two `sed`s of `restore_database`: the sandbox line (with/without `M`) and the `DEFINER` of views are
    /// dropped, other lines stay.
    #[test]
    fn line_filter_matches_sed() {
        assert!(drop_line(b"/*M!999999\\- enable the sandbox mode */ \n"));
        assert!(drop_line(b"/*!999999\\- enable the sandbox mode */\n"));
        assert!(!drop_line(b"/*X!999999\\- enable the sandbox mode */\n"));
        assert!(drop_line(
            b"/*!50013 DEFINER=`root`@`localhost` SQL SECURITY DEFINER */\n"
        ));
        assert!(drop_line(b"x /*! DEFINER=a@b SQL SECURITY DEFINER */ y"));
        assert!(!drop_line(
            b"/*!50013 DEFINER=`root` @x SQL SECURITY DEFINER */\n"
        ));
        assert!(!drop_line(b"/*!40101 SET NAMES utf8mb4 */;\n"));
        assert!(!drop_line(
            b"INSERT INTO `t` VALUES ('DEFINER=x SQL SECURITY DEFINER');\n"
        ));
        assert!(!drop_line(b""));
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("karat-s21-rs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// `__Auth` anywhere (also across the boundary of read chunks) in a two-member gzip file; an OpenPGP packet.
    #[test]
    fn find_auth_and_encryption() {
        let d = tmp("auth");
        let p = d.join("a.sql.gz");
        let mut out = Vec::new();
        for part in [b"-- header\n".to_vec(), {
            let mut v = vec![b'x'; 64 * 1024 - 3];
            v.extend_from_slice(b"__Auth");
            v
        }] {
            let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            e.write_all(&part).unwrap();
            out.extend(e.finish().unwrap());
        }
        std::fs::write(&p, &out).unwrap();
        assert!(contains_auth(&p).unwrap());
        assert!(!is_encrypted(&p).unwrap());
        let q = d.join("b.sql");
        std::fs::write(&q, "CREATE TABLE `tabX`;\n").unwrap();
        assert!(!contains_auth(&q).unwrap());
        std::fs::write(&q, [0x8c, 0x0d, 0x04, 0x09]).unwrap();
        assert!(is_encrypted(&q).unwrap());
        std::fs::write(&q, [0xc3, 0x2e]).unwrap();
        assert!(is_encrypted(&q).unwrap());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// G3E-2: a tar that is already at `<site>/<name>` (also through a path with `..`) -> `SameFileError` with the
    /// `repr` of `shutil.copyfile`, the file is untouched; a tar elsewhere is copied, the copy is deleted, the original
    /// is intact.
    #[test]
    fn extract_files_same_file() {
        let d = tmp("same");
        let site = d.join("site");
        std::fs::create_dir_all(&site).unwrap();
        let tar = site.join("kept-files.tar");
        std::fs::write(&tar, vec![7u8; 10240]).unwrap();
        let via = d
            .join("site")
            .join("..")
            .join("site")
            .join("kept-files.tar");
        for given in [&tar, &via] {
            let Err(Stop::Err(msg)) = extract_files(&site, given) else {
                panic!("must be SameFileError");
            };
            assert_eq!(
                msg,
                format!(
                    "'{}' and '{}' are the same file",
                    tar.display(),
                    tar.display()
                )
            );
            assert_eq!(std::fs::metadata(&tar).unwrap().len(), 10240);
        }
        let quoted = site.join("it's.tar");
        std::fs::write(&quoted, b"x").unwrap();
        let Err(Stop::Err(msg)) = extract_files(&site, &quoted) else {
            panic!("must be SameFileError");
        };
        assert_eq!(
            msg,
            format!(
                "\"{}\" and \"{}\" are the same file",
                quoted.display(),
                quoted.display()
            )
        );
        let other = d.join("other.bin");
        std::fs::write(&other, b"isi").unwrap();
        extract_files(&site, &other)
            .map_err(|e| format!("{e:?}"))
            .unwrap();
        assert_eq!(std::fs::read(&other).unwrap(), b"isi");
        assert!(!site.join("other.bin").exists());
        assert_eq!(
            normpath(Path::new("/a/./b/../../../c/")),
            PathBuf::from("/c")
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn rstrip_python() {
        assert_eq!(rstrip_chars("x-database.sql.gz", ".gz"), "x-database.sql");
        assert_eq!(rstrip_chars("big.gz", ".gz"), "bi");
        assert_eq!(ident("a`b"), "`a``b`");
    }

    /// Import filter: the sandbox line is dropped, long lines and non-UTF-8 bytes are passed on as is.
    #[test]
    fn feed_filters_lines() {
        let input =
            b"/*M!999999\\- enable the sandbox mode */ \nINSERT INTO t VALUES ('\xff\xfe');\nlast"
                .to_vec();
        let mut out = Vec::new();
        feed(Box::new(std::io::Cursor::new(input)), &mut out).unwrap();
        assert_eq!(out, b"INSERT INTO t VALUES ('\xff\xfe');\nlast".to_vec());
    }
}
