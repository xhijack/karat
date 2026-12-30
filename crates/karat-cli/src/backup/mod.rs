//! `karat backup` (FR-CLI-9, M5-D15, cli C2; port of `frappe/commands/site.py:backup` 857-971 and
//! `frappe/utils/backups.py:BackupGenerator`, `new_backup`, `delete_temp_backups`, `get_backup_path`,
//! `get_or_generate_backup_encryption_key`).
//!
//! Per site (`context.sites`, empty -> `SiteNotSpecifiedError` after the loop): `delete_temp_backups` (any file in the
//! default backup path whose `st_ctime` is >= `keep_backups_for_hours` or 23 hours old), `BackupGenerator` (directory,
//! tables from `--include`/`--exclude`/`conf.backup`), file names in the System Settings time zone, then the steps with
//! `delete_if_step_fails`: the dump (Rust writes the header as the first gzip member, `flate2` compresses the
//! `mariadb-dump` output as the second member; DEV-51), a copy of `site_config.json`, the file tars (`--with-files`;
//! the `tar` binary from the sites cwd, `--compress` = gzip), `gpg` encryption if System Settings `encrypt_backup` is
//! set. On failure -> `Backup failed for Site <site>. Database or site_config.json may be corrupted`, rollback of the
//! files of the earlier steps, exit 1, on to the next site. On success -> the `print_summary` summary and the closing
//! message.
//!
//! Intended differences (not visible from HTTP/DB): the DB password goes through a 0600 `--defaults-extra-file` and the
//! `gpg` passphrase through stdin (`--passphrase-fd 0`), not argv; the gzip header bytes of the first/second member
//! (DEV-51). The rollback deletes every file once (upstream's `lambda: os.remove(path)` binds late, cli.md 6 item 13).

pub mod header;

use crate::mariadb::{ClientCommand, DbParams, MariaDbError, Tool, shlex_quote, which};
use crate::migrate::marker;
use crate::sites::{SiteRunner, get_sites};
use crate::{CliError, GlobalOpts};
use header::{HeaderSpec, dump_header, format_file_size};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `Stamp` from `time::PrimitiveDateTime` (without naming the `time` type in karat-cli).
macro_rules! stamp_of {
    ($t:expr) => {{
        let t = $t;
        Stamp {
            year: t.year(),
            month: u8::from(t.month()),
            day: t.day(),
            hour: t.hour(),
            minute: t.minute(),
            second: t.second(),
            micro: t.microsecond(),
        }
    }};
}

/// `base_tables` (`backups.py:33`), added to `conf.backup.includes`.
pub const BASE_TABLES: [&str; 3] = ["__Auth", "__global_search", "__UserSettings"];

/// `BACKUP_ENCRYPTION_CONFIG_KEY`.
pub const BACKUP_ENCRYPTION_CONFIG_KEY: &str = "backup_encryption_key";

/// Options of `bench backup`. `--verbose` is the same global option ([`GlobalOpts::verbose`]).
#[derive(clap::Args, Debug, Clone, Default)]
pub struct BackupArgs {
    /// Include public and private files.
    #[arg(long)]
    pub with_files: bool,
    /// DocTypes to back up, separated by commas.
    #[arg(
        long = "include",
        visible_alias = "only",
        short = 'i',
        default_value = ""
    )]
    pub include: String,
    /// DocTypes to leave out of the backup, separated by commas.
    #[arg(long, short = 'e', default_value = "")]
    pub exclude: String,
    /// Directory for all files.
    #[arg(long)]
    pub backup_path: Option<PathBuf>,
    /// Path of the database file.
    #[arg(long)]
    pub backup_path_db: Option<PathBuf>,
    /// Path of the public files archive.
    #[arg(long)]
    pub backup_path_files: Option<PathBuf>,
    /// Path of the private files archive.
    #[arg(long)]
    pub backup_path_private_files: Option<PathBuf>,
    /// Path of the config file.
    #[arg(long)]
    pub backup_path_conf: Option<PathBuf>,
    /// Ignore includes/excludes in the config.
    #[arg(long)]
    pub ignore_backup_conf: bool,
    /// Compress public and private files (tgz).
    #[arg(long)]
    pub compress: bool,
    /// Old metadata format.
    #[arg(long)]
    pub old_backup_metadata: bool,
    /// SQLite sites only; on a MariaDB site only a message.
    #[arg(long)]
    pub for_mariadb: bool,
}

/// Error of a backup step.
#[derive(Debug)]
pub enum BackupError {
    Client(MariaDbError),
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Cli(CliError),
    /// `sys.exit(code)` in the middle of a step (`gpg` is not in PATH): the process exits at once, without a rollback.
    Exit(i32),
}

impl std::fmt::Display for BackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BackupError::Client(e) => write!(f, "{e}"),
            BackupError::Io { path, source } => write!(f, "{}: {source}", path.display()),
            BackupError::Cli(e) => write!(f, "{e}"),
            BackupError::Exit(code) => write!(f, "exit {code}"),
        }
    }
}

impl std::error::Error for BackupError {}

impl From<MariaDbError> for BackupError {
    fn from(e: MariaDbError) -> Self {
        BackupError::Client(e)
    }
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> BackupError + '_ {
    move |source| BackupError::Io {
        path: path.to_owned(),
        source,
    }
}

/// `sys.exit(code)` after all resources of the caller are released; stdout is flushed first. Used by S21 commands that
/// replicate bench's `sys.exit(1)` after printing their own message (without the `Error:` line of `main.rs`). Waits for
/// signal handling that is in progress ([`crate::signals::exit`], G3E-3).
pub fn exit_now(code: i32) -> ! {
    crate::signals::exit(code)
}

/// `frappe.utils.get_table_name(doctype)`: `tab<doctype>` unless it starts with `__` (B-4 of review G2: without
/// `karat_db::table_name`).
pub fn get_table_name(doctype: &str) -> String {
    if doctype.starts_with("__") {
        doctype.to_owned()
    } else {
        format!("tab{doctype}")
    }
}

/// `_get_tables(doctypes, existing_tables)`: empty DocTypes are skipped, missing tables are silently dropped.
pub fn get_tables(doctypes: &[String], existing: &[String]) -> Vec<String> {
    doctypes
        .iter()
        .filter(|d| !d.is_empty())
        .map(|d| get_table_name(d))
        .filter(|t| existing.contains(t))
        .collect()
}

/// `include_doctypes.strip().split(",")` (no strip per item, as upstream).
fn split_doctypes(s: &str) -> Vec<String> {
    s.trim().split(',').map(str::to_owned).collect()
}

/// List of strings from `conf.backup.<key>`.
fn conf_list(conf: &karat_core::config::SiteConfig, key: &str) -> Vec<String> {
    conf.get("backup")
        .and_then(|b| b.get(key))
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// `setup_backup_tables` + `set_backup_tables_from_config`: (includes, excludes).
pub fn backup_tables(
    args: &BackupArgs,
    conf: &karat_core::config::SiteConfig,
    existing: &[String],
) -> (Vec<String>, Vec<String>) {
    let mut includes = get_tables(&split_doctypes(&args.include), existing);
    let mut excludes = get_tables(&split_doctypes(&args.exclude), existing);
    if !args.ignore_backup_conf {
        if includes.is_empty() {
            let specified = get_tables(&conf_list(conf, "includes"), existing);
            if !specified.is_empty() {
                includes = specified;
                includes.extend(BASE_TABLES.iter().map(|t| (*t).to_owned()));
            }
        }
        if excludes.is_empty() {
            excludes = get_tables(&conf_list(conf, "excludes"), existing);
        }
    }
    (includes, excludes)
}

/// File names of `set_backup_file_name` (`<ts>-<slug>...`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileNames {
    pub conf: String,
    pub db: String,
    pub public: String,
    pub private: String,
}

/// `set_backup_file_name()`; `ts` = `now_datetime().strftime("%Y%m%d_%H%M%S")` in the System Settings time zone.
pub fn file_names(
    ts: &str,
    site_slug: &str,
    partial: bool,
    compress: bool,
    enc: bool,
) -> FileNames {
    let partial = if partial { "-partial" } else { "" };
    let ext = if compress { "tgz" } else { "tar" };
    let enc = if enc { "-enc" } else { "" };
    FileNames {
        conf: format!("{ts}-{site_slug}-site_config_backup{enc}.json"),
        db: format!("{ts}-{site_slug}{partial}-database{enc}.sql.gz"),
        public: format!("{ts}-{site_slug}-files{enc}.{ext}"),
        private: format!("{ts}-{site_slug}-private-files{enc}.{ext}"),
    }
}

/// `get_backup_path()`: `<site>/<conf.backup_path or private/backups>`.
pub fn backup_dir(site_dir: &Path, conf: &karat_core::config::SiteConfig) -> PathBuf {
    site_dir.join(conf.str("backup_path").unwrap_or("private/backups"))
}

/// `delete_temp_backups(older_than=23)`: every entry of the default backup path whose `st_ctime` is >=
/// `cint(conf.keep_backups_for_hours) or 23` hours old is deleted; an entry that is not a file counts as old
/// (`is_file_old`), then `os.remove` fails for a directory, and that error fails the backup, as upstream. While a
/// migrate or restore of the site is not finished nothing is deleted (DEV-74).
pub fn delete_temp_backups(
    site_dir: &Path,
    conf: &karat_core::config::SiteConfig,
    now_unix: i64,
) -> Result<(), BackupError> {
    let dir = &backup_dir(site_dir, conf);
    let hours = conf
        .int("keep_backups_for_hours")
        .filter(|h| *h != 0)
        .unwrap_or(23);
    if !dir.exists() {
        return Ok(());
    }
    if marker::keeps_backups(site_dir).map_err(|e| BackupError::Cli(CliError::Config(e)))? {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir).map_err(io_err(dir))? {
        let entry = entry.map_err(io_err(dir))?;
        let path = entry.path();
        let old = match std::fs::metadata(&path) {
            Ok(m) if m.is_file() => {
                use std::os::unix::fs::MetadataExt;
                now_unix - m.ctime() >= hours.saturating_mul(3600)
            }
            _ => true,
        };
        if old {
            std::fs::remove_file(&path).map_err(io_err(&path))?;
        }
    }
    Ok(())
}

/// Input of [`BackupGenerator`] read from the site DB (`frappe.connect()`).
#[derive(Debug, Clone)]
pub struct SiteInfo {
    /// `frappe.db.get_tables()`.
    pub tables: Vec<String>,
    /// `frappe.get_system_settings("encrypt_backup")`.
    pub encrypt_backup: bool,
    /// `now_datetime()` in the System Settings time zone, `%Y%m%d_%H%M%S`.
    pub timestamp: String,
    /// The System Settings time zone (`now()` of the summary).
    pub time_zone: String,
}

/// Result of a successful backup.
#[derive(Debug, Clone)]
pub struct BackupDone {
    pub conf: PathBuf,
    pub db: PathBuf,
    pub public: PathBuf,
    pub private: PathBuf,
    /// The path as upstream stores it (`backup_path_*`: relative `./<site>/private/backups/...` without
    /// `--backup-path`, or as given in the option), order conf/db/public/private; only for the column width of
    /// `print_summary` (`max(len(x["path"]))`), while `os.path.abspath` is what gets printed.
    pub shown: [String; 4],
}

impl BackupDone {
    /// `get_summary()` + `print_summary()` without the title line.
    pub fn summary_lines(&self) -> Result<Vec<String>, BackupError> {
        let mut rows = vec![("config", &self.conf), ("database", &self.db)];
        let mut shown = vec![&self.shown[0], &self.shown[1]];
        if self.public.exists() && self.private.exists() {
            rows.push(("public", &self.public));
            rows.push(("private", &self.private));
            shown.extend([&self.shown[2], &self.shown[3]]);
        }
        let title = rows.iter().map(|(t, _)| t.len()).max().unwrap_or(0);
        let width = shown.iter().map(|p| p.chars().count()).max().unwrap_or(0);
        rows.iter()
            .map(|(t, p)| {
                let size = std::fs::metadata(p).map_err(io_err(p))?.len();
                let mut name = t.to_owned().to_owned();
                if let Some(first) = name.get_mut(0..1) {
                    first.make_ascii_uppercase();
                }
                let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
                Ok(format!(
                    "{name:title$}: {:width$} {}",
                    abs.display().to_string(),
                    format_file_size(size)
                ))
            })
            .collect()
    }
}

/// `BackupGenerator` for one site (blocking; called through `spawn_blocking`).
#[derive(Debug)]
pub struct BackupGenerator<'a> {
    pub args: &'a BackupArgs,
    pub verbose: bool,
    pub site: &'a str,
    /// The sites directory (cwd of `tar`, `frappe.get_site_path` relative `./<site>`).
    pub sites_dir: PathBuf,
    pub conf: &'a karat_core::config::SiteConfig,
    pub info: &'a SiteInfo,
    /// `frappe.__version__`.
    pub frappe_version: &'a str,
    /// Files that are done (deleted on rollback).
    pub created: Vec<PathBuf>,
    /// The encryption key this process generated (`update_site_config` updates `frappe.conf`).
    generated_key: Option<String>,
}

impl<'a> BackupGenerator<'a> {
    pub fn new(
        args: &'a BackupArgs,
        verbose: bool,
        site: &'a str,
        sites_dir: &Path,
        conf: &'a karat_core::config::SiteConfig,
        info: &'a SiteInfo,
        frappe_version: &'a str,
    ) -> BackupGenerator<'a> {
        BackupGenerator {
            args,
            verbose,
            site,
            sites_dir: std::path::absolute(sites_dir).unwrap_or_else(|_| sites_dir.to_owned()),
            conf,
            info,
            frappe_version,
            created: Vec::new(),
            generated_key: None,
        }
    }

    fn site_dir(&self) -> PathBuf {
        self.sites_dir.join(self.site)
    }

    fn abs(p: &Path) -> PathBuf {
        std::path::absolute(p).unwrap_or_else(|_| p.to_owned())
    }

    /// `setup_backup_directory()`.
    fn setup_backup_directory(&self) -> Result<(), BackupError> {
        let a = self.args;
        let specified = a.backup_path.is_some()
            || a.backup_path_db.is_some()
            || a.backup_path_files.is_some()
            || a.backup_path_private_files.is_some()
            || a.backup_path_conf.is_some();
        if !specified {
            let dir = backup_dir(&self.site_dir(), self.conf);
            return std::fs::create_dir_all(&dir).map_err(io_err(&dir));
        }
        if let Some(dir) = &a.backup_path {
            std::fs::create_dir_all(dir).map_err(io_err(dir))?;
        }
        for p in [
            &a.backup_path_files,
            &a.backup_path_db,
            &a.backup_path_private_files,
            &a.backup_path_conf,
        ]
        .into_iter()
        .flatten()
        {
            if let Some(dir) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir).map_err(io_err(dir))?;
            }
        }
        Ok(())
    }

    /// Runs the whole `new_backup(force=True)` after `delete_temp_backups`.
    pub fn run(&mut self) -> Result<BackupDone, BackupError> {
        self.setup_backup_directory()?;
        let (includes, excludes) = backup_tables(self.args, self.conf, &self.info.tables);
        let spec = HeaderSpec {
            version: self.frappe_version,
            branch: "N/A",
            old_backup_metadata: self.args.old_backup_metadata,
            site: self.site,
            includes: &includes,
            excludes: &excludes,
        };
        let names = file_names(
            &self.info.timestamp,
            &self.site.replace('.', "_"),
            spec.partial(),
            self.args.compress,
            self.info.encrypt_backup,
        );
        let base = match &self.args.backup_path {
            Some(p) => p.clone(),
            None => backup_dir(&self.site_dir(), self.conf),
        };
        let pick = |given: &Option<PathBuf>, name: &str| {
            Self::abs(&given.clone().unwrap_or_else(|| base.join(name)))
        };
        // `get_backup_path()` relative to the sites cwd: `./<site>/<backup_path>`.
        let base_shown = match &self.args.backup_path {
            Some(p) => p.to_string_lossy().into_owned(),
            None => format!(
                "./{}/{}",
                self.site,
                self.conf.str("backup_path").unwrap_or("private/backups")
            ),
        };
        let show = |given: &Option<PathBuf>, name: &str| match given {
            Some(p) => p.to_string_lossy().into_owned(),
            None if base_shown.ends_with('/') => format!("{base_shown}{name}"),
            None => format!("{base_shown}/{name}"),
        };
        let a = self.args;
        let done = BackupDone {
            conf: pick(&a.backup_path_conf, &names.conf),
            db: pick(&a.backup_path_db, &names.db),
            public: pick(&a.backup_path_files, &names.public),
            private: pick(&a.backup_path_private_files, &names.private),
            shown: [
                show(&a.backup_path_conf, &names.conf),
                show(&a.backup_path_db, &names.db),
                show(&a.backup_path_files, &names.public),
                show(&a.backup_path_private_files, &names.private),
            ],
        };
        let db = done.db.clone();
        if a.backup_path_db.is_none() {
            // The default name only goes down to the second, and another backup can be a restore point of migrate: do
            // not overwrite it. Outside `step`, which deletes its file on failure.
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&db)
                .map_err(io_err(&db))?;
        }
        self.step(std::slice::from_ref(&db), |g| g.take_dump(&spec, &db))?;
        let conf_path = done.conf.clone();
        self.step(std::slice::from_ref(&conf_path), |g| {
            g.copy_site_config(&conf_path)
        })?;
        if self.args.with_files {
            let (public, private) = (done.public.clone(), done.private.clone());
            self.step(&[public.clone(), private.clone()], |g| {
                g.backup_files(&public, &private)
            })?;
        }
        if self.info.encrypt_backup {
            self.backup_encryption(&[&done.db, &done.public, &done.private])?;
        }
        Ok(done)
    }

    /// `delete_if_step_fails(step, *paths)`.
    fn step(
        &mut self,
        paths: &[PathBuf],
        f: impl FnOnce(&mut Self) -> Result<(), BackupError>,
    ) -> Result<(), BackupError> {
        if let Err(e) = f(self) {
            for p in paths {
                if p.exists() {
                    let _ = std::fs::remove_file(p);
                }
            }
            return Err(e);
        }
        self.created.extend(paths.iter().cloned());
        Ok(())
    }

    /// `rollback_callback.run()`: deletes the files of the steps that are done.
    pub fn rollback(&mut self) {
        for p in self.created.drain(..) {
            let _ = std::fs::remove_file(p);
        }
    }

    /// `take_dump()` MariaDB.
    fn take_dump(&self, spec: &HeaderSpec<'_>, path: &Path) -> Result<(), BackupError> {
        if self.args.for_mariadb {
            println!("Site already uses MariaDB; ignoring --for-mariadb.");
        }
        let head = dump_header(spec);
        if spec.partial()
            && self.verbose
            && let Some(info) = spec.backup_info()
        {
            // `print("".join(backup_info), "\n")`.
            println!("{info} \n");
        }
        // First gzip member: the header (`gzip.open(path, "wt")`, FNAME without `.gz`, level 9).
        let file = std::fs::File::create(path).map_err(io_err(path))?;
        let stem = path
            .file_name()
            .map(|n| n.to_string_lossy().trim_end_matches(".gz").to_owned())
            .unwrap_or_default();
        let mut enc = flate2::GzBuilder::new()
            .filename(stem.into_bytes())
            .write(file, flate2::Compression::best());
        enc.write_all(head.as_bytes()).map_err(io_err(path))?;
        enc.finish().map_err(io_err(path))?;

        let db_name = self.conf.db_name().unwrap_or_default();
        let extra: Vec<String> = if !spec.includes.is_empty() {
            spec.includes.to_vec()
        } else {
            spec.excludes
                .iter()
                .map(|t| format!("--ignore-table={db_name}.{t}"))
                .collect()
        };
        let params = DbParams::for_site(self.conf);
        let cmd = ClientCommand::new(Tool::Dump, &params, db_name, &extra, "take a backup")?;
        if self.verbose {
            let gzip = which("gzip").map_or_else(|| "gzip".to_owned(), |p| p.display().to_string());
            println!(
                "set -o pipefail; {} | {gzip} >> {}\n",
                cmd.display(),
                shlex_quote(&path.to_string_lossy())
            );
        }
        // Second gzip member: the dump output (`| gzip >> path`, level 6).
        let out = std::fs::OpenOptions::new()
            .append(true)
            .open(path)
            .map_err(io_err(path))?;
        let enc = flate2::write::GzEncoder::new(out, flate2::Compression::default());
        let display = cmd.display();
        pipe_to(cmd.command(true), enc, &display).map(|_| ())
    }

    /// `copy_site_config()`. A key that `migrate --all-sites` is currently holding closed is copied with the operator's
    /// value, so that a site rebuilt from this copy is not closed.
    fn copy_site_config(&self, dest: &Path) -> Result<(), BackupError> {
        let src = self.site_dir().join("site_config.json");
        let reopened = marker::reopened_config(&self.site_dir())
            .map_err(|e| BackupError::Cli(CliError::Config(e)))?;
        let text = match reopened {
            Some(text) => text.into_bytes(),
            None => std::fs::read(&src).map_err(io_err(&src))?,
        };
        std::fs::write(dest, text).map_err(io_err(dest))
    }

    /// `backup_files()`: `tar -cf <path> ./<site>/<folder>/files` or `tar cf - ... | gzip > <path>` from the sites cwd.
    fn backup_files(&self, public: &Path, private: &Path) -> Result<(), BackupError> {
        for (folder, dest) in [("public", public), ("private", private)] {
            let files_path = format!("./{}/{folder}/files", self.site);
            let result = if self.args.compress {
                let mut cmd = low_priority("tar");
                cmd.args(["cf", "-", &files_path])
                    .current_dir(&self.sites_dir);
                let file = std::fs::File::create(dest).map_err(io_err(dest))?;
                let enc = flate2::write::GzEncoder::new(file, flate2::Compression::default());
                pipe_to(cmd, enc, "tar")
            } else {
                let mut cmd = low_priority("tar");
                cmd.arg("-cf")
                    .arg(dest)
                    .arg(&files_path)
                    .current_dir(&self.sites_dir)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                run_capture(cmd, "tar")
            };
            match result {
                Ok(stderr) => {
                    if self.verbose && !stderr.is_empty() {
                        println!("{stderr}");
                    }
                }
                Err(BackupError::Client(MariaDbError::Failed { stderr, .. }))
                    if stderr.contains("file changed as we read it") =>
                {
                    println!(
                        "Ignoring `tar: file changed as we read it` to prevent backup failure"
                    );
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// `get_or_generate_backup_encryption_key()`: `conf.backup_encryption_key`, or a `Fernet.generate_key()` that is
    /// written to `site_config.json`.
    fn encryption_key(&mut self) -> Result<String, BackupError> {
        if let Some(k) = self
            .conf
            .str(BACKUP_ENCRYPTION_CONFIG_KEY)
            .filter(|k| !k.is_empty())
        {
            return Ok(k.to_owned());
        }
        if let Some(k) = &self.generated_key {
            return Ok(k.clone());
        }
        let key = fernet_key().map_err(|e| BackupError::Cli(CliError::CommandFailed(e)))?;
        karat_core::config::update_site_config(
            &self.site_dir(),
            BACKUP_ENCRYPTION_CONFIG_KEY,
            key.clone().into(),
        )
        .map_err(|e| BackupError::Cli(CliError::Config(e)))?;
        self.generated_key = Some(key.clone());
        Ok(key)
    }

    /// `backup_encryption()`: `gpg -c` for the db/public/private files that exist, then rename `<f>.gpg` -> `<f>`.
    fn backup_encryption(&mut self, paths: &[&PathBuf]) -> Result<(), BackupError> {
        let Some(gpg) = which("gpg") else {
            println!("Please install `gpg` and ensure its available in your PATH");
            return Err(BackupError::Exit(1));
        };
        for path in paths {
            if !path.exists() {
                continue;
            }
            let result = self.encryption_key().and_then(|key| {
                gpg_run(&gpg, &key, &["-c".as_ref(), path.as_os_str()])?;
                let gpg_path = PathBuf::from(format!("{}.gpg", path.display()));
                std::fs::rename(&gpg_path, path).map_err(io_err(&gpg_path))
            });
            if let Err(err) = result {
                println!("{err}");
                println!("Error occurred during encryption. Files are stored without encryption.");
            }
        }
        Ok(())
    }
}

/// `Fernet.generate_key().decode()`: `urlsafe_b64encode(os.urandom(32))` (44 characters).
pub fn fernet_key() -> Result<String, String> {
    let hex = karat_core::random::generate_hash(64).map_err(|e| e.to_string())?;
    let bytes: Vec<u8> = (0..32)
        .map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2).unwrap_or("00"), 16).unwrap_or(0))
        .collect();
    Ok(urlsafe_b64(&bytes))
}

/// `base64.urlsafe_b64encode` with padding.
pub fn urlsafe_b64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(T[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `gpg --yes --pinentry-mode loopback <args>` with the passphrase on stdin (`--batch --passphrase-fd 0`, DEV-51;
/// upstream puts `--passphrase <key>` in argv). The exit status is not checked (`execute_in_shell(command)` without
/// `check_exit_code`): the caller judges the result by the existence of the output file. The child is registered in
/// [`crate::signals`] (G3E-3).
pub fn gpg_run(gpg: &Path, passphrase: &str, args: &[&std::ffi::OsStr]) -> Result<(), BackupError> {
    let mut cmd = Command::new(gpg);
    cmd.args([
        "--batch",
        "--yes",
        "--passphrase-fd",
        "0",
        "--pinentry-mode",
        "loopback",
    ])
    .args(args);
    crate::signals::output(&mut cmd, Some(format!("{passphrase}\n").as_bytes()))
        .map_err(io_err(gpg))?;
    Ok(())
}

/// A `Command` with `nice -n 10` if the `nice` binary exists (`execute_in_shell(low_priority=True)`).
fn low_priority(bin: &str) -> Command {
    match which("nice") {
        Some(nice) => {
            let mut c = Command::new(nice);
            c.args(["-n", "10", bin]);
            c
        }
        None => Command::new(bin),
    }
}

/// Runs `cmd` (the child is registered in [`crate::signals`]) and returns stderr; a non-zero status ->
/// `CommandFailedError`.
fn run_capture(mut cmd: Command, display: &str) -> Result<String, BackupError> {
    let out = crate::signals::output(&mut cmd, None)
        .map_err(|e| MariaDbError::io(display.to_owned(), e))?;
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    if !out.status.success() {
        return Err(BackupError::Client(MariaDbError::Failed {
            command: display.to_owned(),
            code: out.status.code().unwrap_or(-1),
            stderr,
        }));
    }
    Ok(stderr)
}

/// Streams the stdout of `cmd` into `sink` (gzip), with stderr read on a separate thread; a non-zero status -> error
/// (`set -o pipefail`). Returns stderr. The child is registered in [`crate::signals`] (G3E-3).
fn pipe_to<W: Write>(
    mut cmd: Command,
    mut sink: flate2::write::GzEncoder<W>,
    display: &str,
) -> Result<String, BackupError> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child =
        crate::signals::spawn(&mut cmd).map_err(|e| MariaDbError::io(display.to_owned(), e))?;
    let stderr_thread = child.stderr.take().map(|mut err| {
        std::thread::spawn(move || {
            let mut s = Vec::new();
            let _ = err.read_to_end(&mut s);
            s
        })
    });
    let copied = match child.stdout.take() {
        Some(mut out) => std::io::copy(&mut out, &mut sink),
        None => Ok(0),
    };
    let finished = sink.finish().map(|_| ());
    let status = child
        .wait()
        .map_err(|e| MariaDbError::io(display.to_owned(), e))?;
    let stderr = stderr_thread
        .and_then(|t| t.join().ok())
        .map(|b| String::from_utf8_lossy(&b).trim().to_owned())
        .unwrap_or_default();
    if !status.success() {
        return Err(BackupError::Client(MariaDbError::Failed {
            command: display.to_owned(),
            code: status.code().unwrap_or(-1),
            stderr,
        }));
    }
    copied.map_err(|e| MariaDbError::io(display.to_owned(), e))?;
    finished.map_err(|e| MariaDbError::io(display.to_owned(), e))?;
    Ok(stderr)
}

/// The pinned frappe version (`frappe.__version__` from `frappe/__init__.py`; M5-D15).
pub fn frappe_version(files: &karat_core::AppFiles) -> Result<String, CliError> {
    files
        .read_to_string("frappe", "__init__.py")?
        .as_deref()
        .and_then(karat_sdk::app::parse_version)
        .ok_or_else(|| {
            let source = files
                .source("frappe")
                .map_or_else(|| "not found".to_owned(), |s| s.to_string());
            CliError::CommandFailed(format!("frappe __version__ not found (source {source})"))
        })
}

/// Reads the input from the site DB (`frappe.connect()`): tables, `encrypt_backup`, the current time in the System
/// Settings time zone.
async fn site_info(runner: &SiteRunner, site: &str) -> Result<SiteInfo, CliError> {
    runner
        .run(site, |ctx| {
            Box::pin(async move {
                let rows = karat_db::sql(
                    &mut ctx.db,
                    "select table_name as name from information_schema.tables where table_schema = database()",
                    &[],
                )
                .await
                .map_err(karat_core::FrappeError::internal)?;
                let tables = rows
                    .iter()
                    .filter_map(|r| r.get("name").and_then(karat_core::Value::as_str))
                    .map(str::to_owned)
                    .collect();
                let now = ctx.now()?;
                Ok(SiteInfo {
                    tables,
                    encrypt_backup: ctx.system_settings.truthy("encrypt_backup"),
                    timestamp: stamp_of!(now).ts(),
                    time_zone: ctx.system_settings.time_zone().to_owned(),
                })
            })
        })
        .await
}

/// Naive time (System Settings time zone) for file names and the summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub micro: u32,
}

impl Stamp {
    /// `strftime("%Y%m%d_%H%M%S")`.
    pub fn ts(&self) -> String {
        format!(
            "{:04}{:02}{:02}_{:02}{:02}{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// `frappe.utils.now()`: `%Y-%m-%d %H:%M:%S.%f`.
    pub fn now_str(&self) -> String {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:06}",
            self.year, self.month, self.day, self.hour, self.minute, self.second, self.micro
        )
    }
}

/// `karat backup`. SIGINT/SIGTERM/SIGHUP ([`crate::signals`], G3E-3): the dump/`tar`/`gpg` child is killed and the
/// option file of DEV-51 is deleted; partial backup files stay, as upstream.
pub async fn backup(opts: &GlobalOpts, args: BackupArgs) -> anyhow::Result<()> {
    crate::signals::install()?;
    let code = backup_sites(opts, &args).await?;
    if code != 0 {
        exit_now(code);
    }
    Ok(())
}

/// The site loop of `commands/site.py:backup`; the exit code.
pub async fn backup_sites(opts: &GlobalOpts, args: &BackupArgs) -> Result<i32, CliError> {
    let sites = get_sites(opts)?;
    if sites.is_empty() {
        return Err(CliError::SiteNotSpecified);
    }
    let runner = SiteRunner::new(opts).await?;
    let version = frappe_version(&crate::app_config::app_files(opts))?;
    let verbose = opts.verbose;
    let mut exit_code = 0;
    for site in &sites {
        let result = backup_one(opts, &runner, site, args, &version).await;
        match result {
            Ok((done, conf, tz)) => {
                let encrypt = done.1;
                let done = done.0;
                if encrypt && conf.str("encryption_key").is_some_and(|k| !k.is_empty()) {
                    println!(
                        "Backup encryption is turned on. Please note the backup encryption key."
                    );
                }
                let now = karat_core::clock::utc_to_zone(runner.state().clock.now_utc(), &tz)
                    .map(|t| stamp_of!(t).now_str())
                    .unwrap_or_default();
                println!("Backup Summary for {site} at {now}");
                match done.summary_lines() {
                    Ok(lines) => lines.iter().for_each(|l| println!("{l}")),
                    Err(e) => println!("{e}"),
                }
                println!(
                    "Backup for Site {site} has been successfully completed{}",
                    if args.with_files { " with files" } else { "" }
                );
            }
            Err(BackupError::Exit(code)) => exit_now(code),
            Err(e) => {
                println!(
                    "Backup failed for Site {site}. Database or site_config.json may be corrupted"
                );
                if verbose {
                    println!("{e}");
                }
                exit_code = 1;
            }
        }
    }
    Ok(exit_code)
}

type OneResult = ((BackupDone, bool), karat_core::config::SiteConfig, String);

async fn backup_one(
    opts: &GlobalOpts,
    runner: &SiteRunner,
    site: &str,
    args: &BackupArgs,
    version: &str,
) -> Result<OneResult, BackupError> {
    let info = site_info(runner, site).await.map_err(BackupError::Cli)?;
    let conf = karat_core::config::site_config(&opts.sites, Some(site))
        .map_err(|e| BackupError::Cli(CliError::Config(e)))?;
    let sites_dir = opts.sites.clone();
    let site_owned = site.to_owned();
    let args = args.clone();
    let version = version.to_owned();
    let verbose = opts.verbose;
    let now_unix = runner.state().clock.now_utc().unix_timestamp();
    let conf2 = conf.clone();
    let tz = info.time_zone.clone();
    let encrypt = info.encrypt_backup;
    let done = tokio::task::spawn_blocking(move || {
        delete_temp_backups(&sites_dir.join(&site_owned), &conf2, now_unix)?;
        let mut g = BackupGenerator::new(
            &args,
            verbose,
            &site_owned,
            &sites_dir,
            &conf2,
            &info,
            &version,
        );
        let out = g.run();
        if out.is_err() && !matches!(out, Err(BackupError::Exit(_))) {
            g.rollback();
        }
        out
    })
    .await
    .map_err(|e| BackupError::Cli(CliError::CommandFailed(e.to_string())))??;
    Ok(((done, encrypt), conf, tz))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::config::SiteConfig;

    /// Site config from JSON text through a temporary file (`karat_core::config::site_config`).
    fn conf(json: &str) -> SiteConfig {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("karat-s21-conf-{}-{n}", std::process::id()));
        std::fs::create_dir_all(dir.join("s")).unwrap();
        std::fs::write(dir.join("s").join("site_config.json"), json).unwrap();
        let c = karat_core::config::site_config(&dir, Some("s")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        c
    }

    /// `set_backup_file_name` (cli.md 2.1 item 3).
    #[test]
    fn backup_file_names() {
        let n = file_names("20261213_222848", "oracle_localhost", false, false, false);
        assert_eq!(n.db, "20261213_222848-oracle_localhost-database.sql.gz");
        assert_eq!(
            n.conf,
            "20261213_222848-oracle_localhost-site_config_backup.json"
        );
        assert_eq!(n.public, "20261213_222848-oracle_localhost-files.tar");
        assert_eq!(
            n.private,
            "20261213_222848-oracle_localhost-private-files.tar"
        );
        let n = file_names("t", "s", true, true, true);
        assert_eq!(n.db, "t-s-partial-database-enc.sql.gz");
        assert_eq!(n.conf, "t-s-site_config_backup-enc.json");
        assert_eq!(n.public, "t-s-files-enc.tgz");
        assert_eq!(n.private, "t-s-private-files-enc.tgz");
    }

    /// `_get_tables` drops DocTypes that do not exist; `--include` without `base_tables`; `conf.backup.includes`
    /// plus `base_tables`; `--ignore-backup-conf`.
    #[test]
    fn include_exclude_tables() {
        let existing: Vec<String> = ["tabKT Simple", "tabToDo", "__Auth"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let args = BackupArgs {
            include: "KT Simple,ToDo,Nonexistent DT".into(),
            ..BackupArgs::default()
        };
        let (inc, exc) = backup_tables(&args, &conf("{}"), &existing);
        assert_eq!(inc, ["tabKT Simple", "tabToDo"]);
        assert!(exc.is_empty());
        let args = BackupArgs {
            include: "KT Simple, ToDo".into(),
            ..BackupArgs::default()
        };
        assert_eq!(
            backup_tables(&args, &conf("{}"), &existing).0,
            ["tabKT Simple"]
        );
        let c = conf(r#"{"backup": {"includes": ["ToDo", "Nope"], "excludes": ["KT Simple"]}}"#);
        let (inc, exc) = backup_tables(&BackupArgs::default(), &c, &existing);
        assert_eq!(
            inc,
            ["tabToDo", "__Auth", "__global_search", "__UserSettings"]
        );
        assert_eq!(exc, ["tabKT Simple"]);
        let args = BackupArgs {
            ignore_backup_conf: true,
            ..BackupArgs::default()
        };
        let (inc, exc) = backup_tables(&args, &c, &existing);
        assert!(inc.is_empty() && exc.is_empty());
        assert_eq!(get_table_name("__Auth"), "__Auth");
    }

    /// `delete_temp_backups`: old files are deleted, new files stay, `keep_backups_for_hours`.
    #[test]
    fn delete_temporary_backups() {
        let site = std::env::temp_dir().join(format!("karat-s21-tmpbk-{}", std::process::id()));
        let dir = site.join("private/backups");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x.sql.gz");
        std::fs::write(&f, "x").unwrap();
        use std::os::unix::fs::MetadataExt;
        let ctime = std::fs::metadata(&f).unwrap().ctime();
        delete_temp_backups(&site, &conf("{}"), ctime + 22 * 3600).unwrap();
        assert!(f.exists());
        delete_temp_backups(
            &site,
            &conf(r#"{"keep_backups_for_hours": 30}"#),
            ctime + 23 * 3600,
        )
        .unwrap();
        assert!(f.exists());
        delete_temp_backups(&site, &conf("{}"), ctime + 23 * 3600).unwrap();
        assert!(!f.exists());
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        assert!(delete_temp_backups(&site, &conf("{}"), ctime).is_err());
        std::fs::remove_dir_all(&site).unwrap();
    }

    /// While a migrate or restore is not finished no backup is deleted, whatever its age: a backup made by the operator
    /// and the original `.gpg` that a restore is decrypting can also be the only copy. Once it is finished they are all
    /// old again.
    #[test]
    fn backup_kept_while_migrate_or_restore_is_unfinished() {
        use std::os::unix::fs::MetadataExt;
        let site = std::env::temp_dir().join(format!("karat-s18-tmpbk-{}", std::process::id()));
        let dir = site.join("private/backups");
        std::fs::create_dir_all(&dir).unwrap();
        let files = ["titik.sql.gz", "titik.sql.gz.gpg", "operator.sql.gz"].map(|n| dir.join(n));
        for file in &files {
            std::fs::write(file, "x").unwrap();
        }
        let aged = std::fs::metadata(&files[2]).unwrap().ctime() + 48 * 3600;
        let present = || files.iter().filter(|f| f.exists()).count();

        marker::begin(&site, Some(&files[0])).unwrap();
        delete_temp_backups(&site, &conf("{}"), aged).unwrap();
        assert_eq!(present(), 3);
        marker::finish(&site).unwrap();

        let restoring = marker::Restoring {
            dump: files[0].clone(),
            ..marker::Restoring::default()
        };
        marker::begin_restore(&site, &restoring).unwrap();
        delete_temp_backups(&site, &conf("{}"), aged).unwrap();
        assert_eq!(present(), 3);
        marker::finish_restore(&site).unwrap();

        delete_temp_backups(&site, &conf("{}"), aged).unwrap();
        assert_eq!(present(), 0);
        std::fs::remove_dir_all(&site).unwrap();
    }

    /// A backup made while `--all-sites` holds the site closed copies the operator's value; otherwise the file is
    /// copied as is.
    #[test]
    fn config_copy_without_migrate_closing() {
        let sites = std::env::temp_dir().join(format!("karat-s18-salin-{}", std::process::id()));
        let site = sites.join("a.localhost");
        std::fs::create_dir_all(&site).unwrap();
        let original = r#"{"pause_scheduler": 0,  "db_name": "x"}"#;
        std::fs::write(site.join("site_config.json"), original).unwrap();
        let (args, conf) = (BackupArgs::default(), conf(original));
        let info = SiteInfo {
            tables: Vec::new(),
            encrypt_backup: false,
            timestamp: String::new(),
            time_zone: String::new(),
        };
        let g = BackupGenerator::new(&args, false, "a.localhost", &sites, &conf, &info, "16");
        let copy = || {
            let dest = sites.join("salinan.json");
            g.copy_site_config(&dest).unwrap();
            std::fs::read_to_string(dest).unwrap()
        };
        assert_eq!(copy(), original);
        marker::close_site(&site).unwrap();
        let content: serde_json::Value = serde_json::from_str(&copy()).unwrap();
        assert_eq!(
            content,
            serde_json::json!({"pause_scheduler": 0, "db_name": "x"})
        );
        std::fs::remove_dir_all(&sites).unwrap();
    }

    /// A second backup in the same second fails, and the first one stays intact. A failed backup does not leave the
    /// files it had already reserved.
    #[test]
    fn backups_in_the_same_second() {
        let sites = std::env::temp_dir().join(format!("karat-s18-detik-{}", std::process::id()));
        let backups = sites.join("a.localhost/private/backups");
        std::fs::create_dir_all(&backups).unwrap();
        let (args, conf) = (
            BackupArgs::default(),
            conf(r#"{"db_name": "x", "db_socket": "/tidak/ada.sock"}"#),
        );
        let info = SiteInfo {
            tables: Vec::new(),
            encrypt_backup: false,
            timestamp: "20261223_120000".to_owned(),
            time_zone: String::new(),
        };
        let run =
            || BackupGenerator::new(&args, false, "a.localhost", &sites, &conf, &info, "16").run();
        let names = file_names(&info.timestamp, "a_localhost", false, false, false);
        let first = backups.join(names.db);
        std::fs::write(&first, "isi").unwrap();
        let e = run().unwrap_err();
        assert!(
            matches!(&e, BackupError::Io { source, .. } if source.kind() == std::io::ErrorKind::AlreadyExists),
            "{e}"
        );
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "isi");

        std::fs::remove_file(&first).unwrap();
        assert!(run().is_err());
        assert_eq!(std::fs::read_dir(&backups).unwrap().count(), 0);
        std::fs::remove_dir_all(&sites).unwrap();
    }

    /// Summary layout (cli.md 2.1 item 9) and the Fernet key.
    #[test]
    fn summary_and_key() {
        let dir = std::env::temp_dir().join(format!("karat-s21-sum-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mk = |n: &str, size: usize| {
            let p = dir.join(n);
            std::fs::write(&p, vec![b'x'; size]).unwrap();
            p
        };
        let done = BackupDone {
            conf: mk("a-site_config_backup.json", 347),
            db: mk("a-database.sql.gz", 354_611),
            public: dir.join("tidak-ada.tar"),
            private: mk("a-private-files.tar", 10),
            shown: [
                dir.join("a-site_config_backup.json").display().to_string(),
                dir.join("a-database.sql.gz").display().to_string(),
                String::new(),
                String::new(),
            ],
        };
        let lines = done.summary_lines().unwrap();
        assert_eq!(lines.len(), 2, "no public files -> no file line");
        let w = done
            .conf
            .to_string_lossy()
            .len()
            .max(done.db.to_string_lossy().len());
        assert_eq!(
            lines[0],
            format!("Config  : {:w$} 347.0B", done.conf.display().to_string())
        );
        assert!(lines[1].starts_with("Database: "));
        assert!(lines[1].ends_with(" 346.3KiB"));
        // Without `--backup-path` upstream stores a relative path: column width < absolute path, no padding.
        let rel = BackupDone {
            shown: [
                "./s/private/backups/a.json".into(),
                "./s/private/backups/b.sql.gz".into(),
                String::new(),
                String::new(),
            ],
            ..done.clone()
        };
        let lines = rel.summary_lines().unwrap();
        assert_eq!(
            lines[0],
            format!("Config  : {} 347.0B", done.conf.display())
        );
        std::fs::remove_dir_all(&dir).unwrap();
        let k = fernet_key().unwrap();
        assert_eq!(k.len(), 44);
        assert!(k.ends_with('='));
        assert_eq!(urlsafe_b64(b"\xfb\xff"), "-_8=");
        assert_eq!(urlsafe_b64(b"abc"), "YWJj");
    }

    #[test]
    fn time_format() {
        let t = Stamp {
            year: 2026,
            month: 12,
            day: 13,
            hour: 22,
            minute: 28,
            second: 49,
            micro: 435_008,
        };
        assert_eq!(t.ts(), "20261213_222849");
        assert_eq!(t.now_str(), "2026-12-13 22:28:49.435008");
    }
}
