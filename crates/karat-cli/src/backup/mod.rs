//! `karat backup` (FR-CLI-9, M5-D15, cli C2; port `frappe/commands/site.py:backup` 857-971 dan
//! `frappe/utils/backups.py:BackupGenerator`, `new_backup`, `delete_temp_backups`, `get_backup_path`,
//! `get_or_generate_backup_encryption_key`).
//!
//! Per site (`context.sites`, kosong -> `SiteNotSpecifiedError` sesudah loop): `delete_temp_backups` (berkas apa pun
//! di jalur backup bawaan yang `st_ctime`-nya >= `keep_backups_for_hours` atau 23 jam), `BackupGenerator` (direktori,
//! tabel `--include`/`--exclude`/`conf.backup`), nama berkas zona System Settings, lalu langkah dengan
//! `delete_if_step_fails`: dump (header member gzip pertama ditulis Rust, keluaran `mariadb-dump` dikompres `flate2`
//! sebagai member kedua; DEV-51), salinan `site_config.json`, tar berkas (`--with-files`; biner `tar` dari cwd sites,
//! `--compress` = gzip), enkripsi `gpg` bila System Settings `encrypt_backup`. Gagal -> `Backup failed for Site
//! <site>. Database or site_config.json may be corrupted`, rollback berkas langkah sebelumnya, exit 1, lanjut site
//! berikutnya. Sukses -> ringkasan `print_summary` dan pesan selesai.
//!
//! Beda yang disengaja (tidak terlihat dari HTTP/DB): password DB lewat `--defaults-extra-file` 0600 dan passphrase
//! `gpg` lewat stdin (`--passphrase-fd 0`), bukan argv; byte header gzip member pertama/kedua (DEV-51). Rollback
//! menghapus tiap berkas sekali (upstream `lambda: os.remove(path)` late binding, cli.md 6 butir 13).

pub mod header;

use crate::mariadb::{ClientCommand, DbParams, MariaDbError, Tool, shlex_quote, which};
use crate::sites::{SiteRunner, get_sites};
use crate::{CliError, GlobalOpts};
use header::{HeaderSpec, dump_header, format_file_size};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `Stamp` dari `time::PrimitiveDateTime` (tanpa menamai tipe `time` di karat-cli).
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

/// `base_tables` (`backups.py:33`), ditambahkan ke `conf.backup.includes`.
pub const BASE_TABLES: [&str; 3] = ["__Auth", "__global_search", "__UserSettings"];

/// `BACKUP_ENCRYPTION_CONFIG_KEY`.
pub const BACKUP_ENCRYPTION_CONFIG_KEY: &str = "backup_encryption_key";

/// Opsi `bench backup`. `--verbose` adalah opsi global yang sama ([`GlobalOpts::verbose`]).
#[derive(clap::Args, Debug, Clone, Default)]
pub struct BackupArgs {
    /// Sertakan berkas public dan private.
    #[arg(long)]
    pub with_files: bool,
    /// DocType yang di-backup, dipisah koma.
    #[arg(
        long = "include",
        visible_alias = "only",
        short = 'i',
        default_value = ""
    )]
    pub include: String,
    /// DocType yang tidak di-backup, dipisah koma.
    #[arg(long, short = 'e', default_value = "")]
    pub exclude: String,
    /// Direktori untuk semua berkas.
    #[arg(long)]
    pub backup_path: Option<PathBuf>,
    /// Jalur berkas database.
    #[arg(long)]
    pub backup_path_db: Option<PathBuf>,
    /// Jalur berkas public.
    #[arg(long)]
    pub backup_path_files: Option<PathBuf>,
    /// Jalur berkas private.
    #[arg(long)]
    pub backup_path_private_files: Option<PathBuf>,
    /// Jalur berkas config.
    #[arg(long)]
    pub backup_path_conf: Option<PathBuf>,
    /// Abaikan includes/excludes di config.
    #[arg(long)]
    pub ignore_backup_conf: bool,
    /// Kompres berkas public dan private (tgz).
    #[arg(long)]
    pub compress: bool,
    /// Format metadata lama.
    #[arg(long)]
    pub old_backup_metadata: bool,
    /// Site SQLite saja; di site MariaDB hanya pesan.
    #[arg(long)]
    pub for_mariadb: bool,
}

/// Galat langkah backup.
#[derive(Debug)]
pub enum BackupError {
    Client(MariaDbError),
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Cli(CliError),
    /// `sys.exit(code)` di tengah langkah (`gpg` tidak ada di PATH): proses keluar segera, tanpa rollback.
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

/// `sys.exit(code)` sesudah semua sumber daya milik pemanggil dilepas; stdout di-flush dulu. Dipakai perintah S21
/// yang meniru `sys.exit(1)` bench sesudah mencetak pesannya sendiri (tanpa baris `Error:` dari `main.rs`). Menunggu
/// penanganan sinyal yang sedang berjalan ([`crate::signals::exit`], G3E-3).
pub fn exit_now(code: i32) -> ! {
    crate::signals::exit(code)
}

/// `frappe.utils.get_table_name(doctype)`: `tab<doctype>` kecuali berawalan `__` (B-4 review G2: tanpa
/// `karat_db::table_name`).
pub fn get_table_name(doctype: &str) -> String {
    if doctype.starts_with("__") {
        doctype.to_owned()
    } else {
        format!("tab{doctype}")
    }
}

/// `_get_tables(doctypes, existing_tables)`: DocType kosong dilewati, tabel yang tidak ada dibuang diam-diam.
pub fn get_tables(doctypes: &[String], existing: &[String]) -> Vec<String> {
    doctypes
        .iter()
        .filter(|d| !d.is_empty())
        .map(|d| get_table_name(d))
        .filter(|t| existing.contains(t))
        .collect()
}

/// `include_doctypes.strip().split(",")` (tanpa strip per item, seperti upstream).
fn split_doctypes(s: &str) -> Vec<String> {
    s.trim().split(',').map(str::to_owned).collect()
}

/// Daftar string dari `conf.backup.<key>`.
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

/// Nama berkas `set_backup_file_name` (`<ts>-<slug>...`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileNames {
    pub conf: String,
    pub db: String,
    pub public: String,
    pub private: String,
}

/// `set_backup_file_name()`; `ts` = `now_datetime().strftime("%Y%m%d_%H%M%S")` zona System Settings.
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

/// `delete_temp_backups(older_than=23)`: setiap entri jalur backup bawaan yang `st_ctime`-nya sudah >=
/// `cint(conf.keep_backups_for_hours) or 23` jam dihapus; entri yang bukan berkas dianggap tua (`is_file_old`) lalu
/// `os.remove` gagal untuk direktori, dan galat itu menggagalkan backup seperti upstream.
pub fn delete_temp_backups(
    dir: &Path,
    conf: &karat_core::config::SiteConfig,
    now_unix: i64,
) -> Result<(), BackupError> {
    let hours = conf
        .int("keep_backups_for_hours")
        .filter(|h| *h != 0)
        .unwrap_or(23);
    if !dir.exists() {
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

/// Masukan [`BackupGenerator`] yang dibaca dari DB site (`frappe.connect()`).
#[derive(Debug, Clone)]
pub struct SiteInfo {
    /// `frappe.db.get_tables()`.
    pub tables: Vec<String>,
    /// `frappe.get_system_settings("encrypt_backup")`.
    pub encrypt_backup: bool,
    /// `now_datetime()` zona System Settings, `%Y%m%d_%H%M%S`.
    pub timestamp: String,
    /// Zona System Settings (ringkasan `now()`).
    pub time_zone: String,
}

/// Hasil backup yang sukses.
#[derive(Debug, Clone)]
pub struct BackupDone {
    pub conf: PathBuf,
    pub db: PathBuf,
    pub public: PathBuf,
    pub private: PathBuf,
    /// Jalur seperti yang disimpan upstream (`backup_path_*`: relatif `./<site>/private/backups/...` tanpa
    /// `--backup-path`, atau apa adanya dari opsi), urutan conf/db/public/private; hanya untuk lebar kolom
    /// `print_summary` (`max(len(x["path"]))`), sedangkan yang dicetak `os.path.abspath`.
    pub shown: [String; 4],
}

impl BackupDone {
    /// `get_summary()` + `print_summary()` tanpa baris judul.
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

/// `BackupGenerator` untuk satu site (blocking; dipanggil lewat `spawn_blocking`).
#[derive(Debug)]
pub struct BackupGenerator<'a> {
    pub args: &'a BackupArgs,
    pub verbose: bool,
    pub site: &'a str,
    /// Direktori sites (cwd `tar`, `frappe.get_site_path` relatif `./<site>`).
    pub sites_dir: PathBuf,
    pub conf: &'a karat_core::config::SiteConfig,
    pub info: &'a SiteInfo,
    /// `frappe.__version__`.
    pub frappe_version: &'a str,
    /// Berkas yang sudah selesai (dihapus saat rollback).
    pub created: Vec<PathBuf>,
    /// Kunci enkripsi yang dibangkitkan proses ini (`frappe.conf` diperbarui `update_site_config`).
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

    /// Jalankan seluruh `new_backup(force=True)` sesudah `delete_temp_backups`.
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
        // `get_backup_path()` relatif cwd sites: `./<site>/<backup_path>`.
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

    /// `rollback_callback.run()`: hapus berkas langkah yang sudah selesai.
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
        // Member gzip pertama: header (`gzip.open(path, "wt")`, FNAME tanpa `.gz`, tingkat 9).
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
        // Member gzip kedua: keluaran dump (`| gzip >> path`, tingkat 6).
        let out = std::fs::OpenOptions::new()
            .append(true)
            .open(path)
            .map_err(io_err(path))?;
        let enc = flate2::write::GzEncoder::new(out, flate2::Compression::default());
        let display = cmd.display();
        pipe_to(cmd.command(true), enc, &display).map(|_| ())
    }

    /// `copy_site_config()`.
    fn copy_site_config(&self, dest: &Path) -> Result<(), BackupError> {
        let src = self.site_dir().join("site_config.json");
        let text = std::fs::read(&src).map_err(io_err(&src))?;
        std::fs::write(dest, text).map_err(io_err(dest))
    }

    /// `backup_files()`: `tar -cf <path> ./<site>/<folder>/files` atau `tar cf - ... | gzip > <path>` dari cwd sites.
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

    /// `get_or_generate_backup_encryption_key()`: `conf.backup_encryption_key`, atau `Fernet.generate_key()` yang
    /// ditulis ke `site_config.json`.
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

    /// `backup_encryption()`: `gpg -c` untuk berkas db/public/private yang ada, lalu ganti nama `<f>.gpg` -> `<f>`.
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

/// `Fernet.generate_key().decode()`: `urlsafe_b64encode(os.urandom(32))` (44 karakter).
pub fn fernet_key() -> Result<String, String> {
    let hex = karat_core::random::generate_hash(64).map_err(|e| e.to_string())?;
    let bytes: Vec<u8> = (0..32)
        .map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2).unwrap_or("00"), 16).unwrap_or(0))
        .collect();
    Ok(urlsafe_b64(&bytes))
}

/// `base64.urlsafe_b64encode` dengan padding.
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

/// `gpg --yes --pinentry-mode loopback <args>` dengan passphrase di stdin (`--batch --passphrase-fd 0`, DEV-51;
/// upstream `--passphrase <key>` di argv). Status keluar tidak diperiksa (`execute_in_shell(command)` tanpa
/// `check_exit_code`): pemanggil menilai hasil lewat keberadaan berkas keluaran. Child terdaftar di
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

/// `Command` dengan `nice -n 10` bila biner `nice` ada (`execute_in_shell(low_priority=True)`).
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

/// Jalankan `cmd` (child terdaftar di [`crate::signals`]), kembalikan stderr; status bukan nol -> `CommandFailedError`.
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

/// Alirkan stdout `cmd` ke `sink` (gzip), stderr dibaca di thread terpisah; status bukan nol -> galat (`set -o
/// pipefail`). Kembalikan stderr. Child terdaftar di [`crate::signals`] (G3E-3).
fn pipe_to<W: Write>(
    mut cmd: Command,
    mut sink: flate2::write::GzEncoder<W>,
    display: &str,
) -> Result<String, BackupError> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = crate::signals::spawn(&mut cmd)
        .map_err(|e| MariaDbError::io(display.to_owned(), e))?;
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

/// Versi frappe terpatok (`frappe.__version__` dari `<apps>/frappe/frappe/__init__.py`; M5-D15).
pub fn frappe_version(apps: &Path) -> Result<String, CliError> {
    let path = apps.join("frappe").join("frappe").join("__init__.py");
    let text = std::fs::read_to_string(&path).map_err(|source| CliError::Io {
        path: path.clone(),
        source,
    })?;
    karat_desk::boot::versions::parse_version(&text).ok_or_else(|| {
        CliError::CommandFailed(format!("__version__ tidak ditemukan di {}", path.display()))
    })
}

/// Baca masukan DB site (`frappe.connect()`): tabel, `encrypt_backup`, waktu sekarang zona System Settings.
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

/// Waktu naive (zona System Settings) untuk nama berkas dan ringkasan.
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

/// `karat backup`. SIGINT/SIGTERM/SIGHUP ([`crate::signals`], G3E-3): child dump/`tar`/`gpg` dimatikan dan berkas
/// opsi DEV-51 dihapus; berkas backup parsial tetap seperti upstream.
pub async fn backup(opts: &GlobalOpts, args: BackupArgs) -> anyhow::Result<()> {
    crate::signals::install()?;
    let code = backup_sites(opts, &args).await?;
    if code != 0 {
        exit_now(code);
    }
    Ok(())
}

/// Loop site `commands/site.py:backup`; kode keluar.
pub async fn backup_sites(opts: &GlobalOpts, args: &BackupArgs) -> Result<i32, CliError> {
    let sites = get_sites(opts)?;
    if sites.is_empty() {
        return Err(CliError::SiteNotSpecified);
    }
    let runner = SiteRunner::new(opts).await?;
    let version = frappe_version(&opts.apps)?;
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
        delete_temp_backups(
            &backup_dir(&sites_dir.join(&site_owned), &conf2),
            &conf2,
            now_unix,
        )?;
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

    /// Config site dari teks JSON lewat berkas sementara (`karat_core::config::site_config`).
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

    /// `set_backup_file_name` (cli.md 2.1 butir 3).
    #[test]
    fn nama_berkas() {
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

    /// `_get_tables` membuang DocType yang tidak ada; `--include` tanpa `base_tables`; `conf.backup.includes`
    /// ditambah `base_tables`; `--ignore-backup-conf`.
    #[test]
    fn tabel_include_exclude() {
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

    /// `delete_temp_backups`: berkas tua dihapus, berkas baru tetap, `keep_backups_for_hours`.
    #[test]
    fn hapus_backup_sementara() {
        let dir = std::env::temp_dir().join(format!("karat-s21-tmpbk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x.sql.gz");
        std::fs::write(&f, "x").unwrap();
        use std::os::unix::fs::MetadataExt;
        let ctime = std::fs::metadata(&f).unwrap().ctime();
        delete_temp_backups(&dir, &conf("{}"), ctime + 22 * 3600).unwrap();
        assert!(f.exists());
        delete_temp_backups(
            &dir,
            &conf(r#"{"keep_backups_for_hours": 30}"#),
            ctime + 23 * 3600,
        )
        .unwrap();
        assert!(f.exists());
        delete_temp_backups(&dir, &conf("{}"), ctime + 23 * 3600).unwrap();
        assert!(!f.exists());
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        assert!(delete_temp_backups(&dir, &conf("{}"), ctime).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Tata letak ringkasan (cli.md 2.1 butir 9) dan kunci Fernet.
    #[test]
    fn ringkasan_dan_kunci() {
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
        assert_eq!(lines.len(), 2, "public tidak ada -> tanpa baris berkas");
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
        // Tanpa `--backup-path` upstream menyimpan jalur relatif: lebar kolom < jalur absolut, tanpa padding.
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
    fn format_waktu() {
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
