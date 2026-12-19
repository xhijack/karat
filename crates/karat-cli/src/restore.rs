//! `karat restore` dan `karat partial-restore` (FR-CLI-9, M5-D15, cli C3/C4; port `frappe/commands/site.py:restore`
//! 160-231, `_restore` 234-330, `restore_backup` 333-384, `partial_restore` 387-447, `_is_encrypted`,
//! `_get_encryption_key`; `frappe/installer.py:_is_scheduler_enabled`, `_new_site`, `install_db`, `install_app`
//! (cabang "already installed"), `clear_site_locks`, `make_site_dirs`, `remove_missing_apps`, `extract_files`,
//! `is_downgrade`, `is_partial`, `partial_restore`, `validate_database_sql`; `frappe/database/mariadb/setup_db.py:
//! setup_database`, `bootstrap_database`, `import_db_from_sql`, `check_compatible_versions`, `get_root_connection`;
//! `frappe/database/db_manager.py:DbManager.restore_database`; `frappe/utils/backups.py:decrypt_backup`).
//!
//! Urutan `restore`: kunci `locks/site_restore.lock` (1 detik), jalur alternatif, deteksi paket OpenPGP + dekripsi
//! `gpg`, `is_partial`, `is_downgrade` (+ konfirmasi kecuali `--force`), `validate_database_sql`; lalu `_new_site`:
//! `enable_scheduler` dibaca dari DB site sebelum drop, `locks/` dihapus, direktori site dibuat, kunci
//! `bench_new_site`, `setup_database` (koneksi root, host dari `select user()`), impor (`MultiGzDecoder` -> buang baris
//! sandbox dan `DEFINER` seperti dua `sed` upstream -> stdin biner `mariadb`), semua kunci Redis site dihapus
//! (`frappe.cache.delete_keys("")`; kunci Karat `karat:jobs:*`/`karat:sched:*` yang di upstream berada di luar
//! keyspace site tetap), cek `tabDefaultValue`, `remove_missing_apps`, tabel bantu `IF NOT EXISTS`, `install_app`
//! (`frappe.clear_cache()`; app yang belum terpasang = D-4 S-CLI-01), `toggle_scheduler` + commit, invalidasi L1
//! proses lain; ekstraksi tar `--strip 2`.
//!
//! `--db-name` dan `--admin-password` diterima dan tidak berpengaruh, seperti upstream (cli.md 6 butir 7). Galat
//! `_new_site` dicetak lalu exit 1 (`print(err); sys.exit(1)`).
//!
//! SIGINT/SIGTERM/SIGHUP ([`crate::signals`], G3E-3): child client/`gpg`/`tar` dimatikan, berkas opsi DEV-51 dihapus,
//! dan dekripsi yang aktif dibersihkan seperti `finally` `decrypt_backup` (plaintext dihapus, `<f>.gpg` kembali ke
//! `<f>`), lalu exit seperti click (`Aborted!`, 1) atau 128 + nomor sinyal.

use crate::backup::header::{Version, backup_version, is_partial, read_dump_header};
use crate::backup::{BackupError, exit_now, frappe_version, gpg_run};
use crate::mariadb::{ClientCommand, DbParams, MariaDbError, Tool, run_sql, sql_str, which};
use crate::sites::{SiteRunner, get_site, get_sites};
use crate::{CliError, GlobalOpts};
use std::io::{BufRead, BufReader, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// Opsi `bench restore`. `--force` dan `--verbose` adalah opsi global yang sama ([`GlobalOpts`]).
#[derive(clap::Args, Debug, Clone, Default)]
pub struct RestoreArgs {
    /// Berkas backup database (`.sql` atau `.sql.gz`).
    pub sql_file_path: PathBuf,
    /// User root MariaDB (bawaan `root`).
    #[arg(long, visible_alias = "mariadb-root-username")]
    pub db_root_username: Option<String>,
    /// Password root MariaDB.
    #[arg(long, visible_alias = "mariadb-root-password")]
    pub db_root_password: Option<String>,
    /// Diterima dan diabaikan seperti upstream (`frappe.conf.db_name` yang dipakai).
    #[arg(long)]
    pub db_name: Option<String>,
    /// Diterima dan tidak berpengaruh untuk backup Frappe (password Administrator dari backup).
    #[arg(long)]
    pub admin_password: Option<String>,
    /// Pasang app sesudah restore (D-4 S-CLI-01 bila app belum terpasang di backup).
    #[arg(long)]
    pub install_app: Vec<String>,
    /// Tar berkas public yang dipulihkan.
    #[arg(long)]
    pub with_public_files: Option<PathBuf>,
    /// Tar berkas private yang dipulihkan.
    #[arg(long)]
    pub with_private_files: Option<PathBuf>,
    /// Kunci enkripsi backup.
    #[arg(long, env = "FRAPPE_BACKUP_ENCRYPTION_KEY")]
    pub encryption_key: Option<String>,
    /// Gagal alih-alih meminta kunci enkripsi.
    #[arg(long)]
    pub non_interactive: bool,
}

/// Opsi `bench partial-restore`.
#[derive(clap::Args, Debug, Clone, Default)]
pub struct PartialRestoreArgs {
    /// Berkas backup partial.
    pub sql_file_path: PathBuf,
    /// Kunci enkripsi backup.
    #[arg(long, env = "FRAPPE_BACKUP_ENCRYPTION_KEY")]
    pub encryption_key: Option<String>,
    /// Gagal alih-alih meminta kunci enkripsi.
    #[arg(long)]
    pub non_interactive: bool,
}

/// Akhir perintah: exit dengan kode (pesan sudah dicetak) atau galat bertipe.
#[derive(Debug)]
enum Stop {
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

fn io_stop(path: &Path) -> impl FnOnce(std::io::Error) -> Stop + '_ {
    move |e| Stop::Err(format!("{}: {e}", path.display()))
}

/// Paket OpenPGP terenkripsi simetris di awal berkas (`gpg -c`): tag 3 format lama (`0x8c`-`0x8f`) atau format baru
/// (`0xc3`). Padanan `_is_encrypted` (`file <path>` memuat `encrypted data`) tanpa biner `file`.
pub fn is_encrypted(path: &Path) -> std::io::Result<bool> {
    let mut first = [0u8; 2];
    let mut f = std::fs::File::open(path)?;
    let n = f.read(&mut first)?;
    if n < 2 {
        return Ok(false);
    }
    Ok(matches!(first[0], 0x8c..=0x8f | 0xc3))
}

/// Baris yang dibuang dua `sed` `DbManager.restore_database`: `/\*M\{0,1\}!999999\\- enable the sandbox mode \*/` dan
/// `/\*![0-9]* DEFINER=[^ ]* SQL SECURITY DEFINER \*/`.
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

/// Semua kemunculan `!999999\- enable the sandbox mode */` didahului `/*` atau `/*M`.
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

/// Pembaca isi SQL: `.gz` lewat `MultiGzDecoder` (dua member: header + dump), selain itu apa adanya (`cat`).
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

/// `zgrep -m1 __Auth <path>` / `grep`: substring di mana saja dalam isi terdekompresi.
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

/// Kunci `filelock(name, timeout=1)` di `<site>/locks/<name>.lock`; dilepas saat drop.
#[derive(Debug)]
struct FileLock(std::fs::File);

impl FileLock {
    fn acquire(site_dir: &Path, name: &str) -> Result<FileLock, Stop> {
        let path = site_dir.join("locks").join(format!("{name}.lock"));
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io_stop(dir))?;
        }
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(io_stop(&path))?;
        let started = std::time::Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(FileLock(file)),
                Err(std::fs::TryLockError::WouldBlock)
                    if started.elapsed() < std::time::Duration::from_secs(1) =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Err(std::fs::TryLockError::WouldBlock) => {
                    return Err(Stop::Err(
                        karat_core::config::ConfigError::LockTimeout {
                            lock_name: name.to_owned(),
                            path: std::path::absolute(&path).unwrap_or(path),
                        }
                        .to_string(),
                    ));
                }
                Err(std::fs::TryLockError::Error(e)) => return Err(io_stop(&path)(e)),
            }
        }
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// `str.rstrip(".gz")` Python (himpunan karakter).
fn rstrip_chars<'a>(s: &'a str, chars: &str) -> &'a str {
    s.trim_end_matches(|c| chars.contains(c))
}

/// `decrypt_backup(file_path, passphrase)`: `<f>` -> `<f>.gpg`, `gpg -o <f> -d <f>.gpg`; saat drop atau saat sinyal
/// ([`crate::signals::guarded`], G3E-3) [`restore_encrypted`] dijalankan. Penggantian nama dan pendaftaran pembersih
/// terjadi di bawah kunci yang sama, jadi sinyal tidak bisa meninggalkan `<f>.gpg` tanpa pembersih.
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
        let gpg_path = PathBuf::from(format!("{}.gpg", path.display()));
        let (p, g) = (path.to_owned(), gpg_path.clone());
        let ((), guard) = crate::signals::guarded(
            || std::fs::rename(path, &gpg_path).map_err(io_stop(path)),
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

/// Blok `finally` `decrypt_backup`: bila `<f>.gpg` ada, berkas terdekripsi (dan `<f>` tanpa akhiran `.gz`) dihapus lalu
/// `<f>.gpg` dikembalikan ke `<f>`.
fn restore_encrypted(path: &Path, gpg_path: &Path) {
    if gpg_path.exists() {
        let _ = std::fs::remove_file(path);
        let stripped = PathBuf::from(rstrip_chars(&path.to_string_lossy(), ".gz"));
        let _ = std::fs::remove_file(stripped);
        let _ = std::fs::rename(gpg_path, path);
    }
}

/// `sys.__stdin__.isatty()` dan bukan `CI`/`--non-interactive`.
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

/// Konteks satu site.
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

/// `_restore`: jalur alternatif `<site>/private/backups/<p>` lalu `../<p>` (relatif direktori sites, cwd bench).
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

/// `get_bench_relative_path(file_path)`: ada -> absolut; tidak ada -> `<sites>/../<p>`; tetap tidak ada -> `Invalid
/// path <p>` exit 1.
fn bench_relative(opts: &GlobalOpts, p: &Path) -> Result<PathBuf, Stop> {
    let full = if p.exists() {
        p.to_owned()
    } else {
        opts.sites.join("..").join(p)
    };
    if !full.exists() {
        println!("Invalid path {}", p.display());
        return Err(Stop::Exit(1));
    }
    Ok(std::path::absolute(&full).unwrap_or(full))
}

/// `click.confirm(warn_message, abort=True)`: `y`/`yes` lanjut, selain itu `Aborted!` exit 1.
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

/// `restore_backup` bagian validasi (sebelum DB disentuh).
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

/// `_is_scheduler_enabled(site)`: `System Settings.enable_scheduler` DB site sebelum restore; galat apa pun -> False.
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
        // `getpass("MySQL root password: ")`: `/dev/tty`, lalu stdin (G4C-4, K-M5-76).
        None => crate::admin::getpass::getpass("MySQL root password: ")
            .map_err(|e| Stop::Err(format!("MySQL root password: {e}")))?,
    };
    Ok(DbParams {
        user,
        password: Some(password),
        ..DbParams::server(&sc.conf)
    })
}

/// Identifier MariaDB berkutip backtick.
fn ident(s: &str) -> String {
    format!("`{}`", s.replace('`', "``"))
}

/// `setup_database(force=True, verbose)`.
fn setup_database(sc: &SiteCtx<'_>, root: &DbParams, verbose: bool) -> Result<(), Stop> {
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
    run_sql(
        root,
        None,
        &format!(
            "DROP DATABASE IF EXISTS {db};\nCREATE DATABASE {db} CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;\n",
            db = ident(&db_name)
        ),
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
        &format!(
            "GRANT {perms} ON {}.* TO {account};\nFLUSH PRIVILEGES;\n",
            ident(&db_name)
        ),
    )?;
    if verbose {
        println!("Granted privileges to user {db_user} and database {db_name}");
    }
    Ok(())
}

/// `check_compatible_versions()`: peringatan versi server di luar 10.6-11.8.
fn check_compatible_versions(sc: &SiteCtx<'_>) {
    let version = run_sql(&sc.params(), Some(sc.db_name()), "select version();\n")
        .ok()
        .and_then(|o| o.lines().next().map(str::to_owned));
    let parsed = version.as_deref().and_then(|v| {
        let base = v.split('-').next().unwrap_or_default();
        let major = base.rsplit_once('.').map_or(base, |(m, _)| m).to_owned();
        let nums: Option<Vec<u32>> = major.split('.').map(|n| n.parse().ok()).collect();
        nums.map(|n| (major, n))
    });
    match parsed {
        Some((v, n)) if n < vec![10, 6] => println!(
            "Warning: MariaDB version {v} is older than 10.6 which is not supported by Frappe"
        ),
        Some((v, n)) if n > vec![11, 8] => println!(
            "Warning: MariaDB version {v} is newer than 11.8 which is not yet tested with Frappe Framework."
        ),
        Some(_) => {}
        None => println!(
            "MariaDB version compatibility checks failed, make sure you're running a supported version."
        ),
    }
}

/// `import_db_from_sql` -> `DbManager.restore_database` tanpa `delete_keys` (pemanggil membersihkan cache): isi SQL
/// terdekompresi disaring baris demi baris lalu dialirkan ke stdin biner client (argumen `get_command` non-dump).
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

/// Salin baris `r` ke `w` kecuali [`drop_line`].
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

/// `frappe.cache.delete_keys("")` sesudah impor: semua kunci `<db>|*` kecuali kunci Karat di luar keyspace site
/// upstream (`karat:jobs:*`, `karat:sched:*`), lalu L1 semua jenis di semua proses dibuang (padanan invalidasi
/// `client_cache` lewat `CLIENT TRACKING`). Kunci slot scheduler `<db>|karat:sched:slot:*` di Redis antrean ikut
/// dibuang (G3D-1, K-M5-53): `last_execution` pulihan membuat slot tersimpan basi, dan upstream tidak punya memori
/// slot (`ScheduledJobType.enqueue` hanya `is_event_due()` dan `is_job_in_queue()`). Lease dan antrean tetap.
async fn purge_site_cache(runner: &SiteRunner, site: &str) -> Result<(), Stop> {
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
    // Pagar slot sudah mengabaikan slot yang job-nya berakhir sebelum keadaan DB dibaca, jadi Redis antrean yang tidak
    // terjangkau di sini hanya dicatat ke stderr (restore DB sudah selesai; upstream tidak menyentuh `redis_queue`, jadi
    // stdout tetap sama dengan `bench restore`).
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

/// Tabel bantu `install_db` (`create_auth_table`, `create_global_search_table`, `create_user_settings_table`;
/// `create_sequence_table` no-op MariaDB).
const AUX_TABLES_SQL: &str = "create table if not exists `__Auth` (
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

/// App yang dibuang `remove_missing_apps` bila tidak bisa di-import (Karat tidak punya keduanya).
const MISSING_APPS: [&str; 2] = ["frappe_subscription", "shopping_cart"];

/// Kerja DB sesudah impor dalam satu `Ctx` (commit di akhir): `remove_missing_apps`, `install_app` (cabang "already
/// installed"; selain itu D-4 S-CLI-01), `toggle_scheduler`, `frappe.clear_cache()`. Hasil: pesan per app.
async fn post_import(
    runner: &SiteRunner,
    site: &str,
    apps: Vec<String>,
    enable_scheduler: bool,
) -> Result<Vec<String>, CliError> {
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
                let mut messages = Vec::new();
                for app in &apps {
                    if !installed.iter().any(|a| a == app) {
                        // STUB S-CLI-01: install_app dari nol (sinkron DocType JSON, patch, fixtures) adalah M6
                        // (SPEC.md:389, :395); D-4 fail-closed sebelum toggle_scheduler dan commit.
                        return Err(karat_core::FrappeError::not_implemented(format!(
                            "install_app {app} saat restore (S-CLI-01, M6 FR-CLI-2/FR-CLI-8)"
                        )));
                    }
                    messages.push(format!("App {app} already installed"));
                }
                crate::scheduler_cmd::toggle_scheduler(ctx, enable_scheduler).await?;
                karat_meta::cache::clear_site_cache(ctx)
                    .await
                    .map_err(karat_core::FrappeError::internal)?;
                Ok(messages)
            })
        })
        .await
}

/// `os.path.normpath` untuk jalur absolut (leksikal: `.` dibuang, `..` memotong satu komponen, tidak melewati akar).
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

/// `shutil._samefile(src, dst)`: `os.path.samefile` (stat mengikuti symlink, `st_dev` dan `st_ino` sama); galat stat
/// -> bukan berkas yang sama.
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

/// `extract_files(site, tar)`: salin tar ke direktori site, `tar xvf <tar> --strip 2` (`.tgz`: `zxvf`) dengan cwd
/// direktori site, lalu salinan dihapus (pada galat salinan tertinggal seperti upstream). Salinan lewat
/// `shutil.copy2(abspath(tar), abs_site_path)`: bila tar sudah berkas yang sama dengan `<site>/<nama>`, `copyfile`
/// melempar `SameFileError` (`'<src>' and '<dst>' are the same file`, `repr`) sebelum menyentuh berkas (G3E-2;
/// `std::fs::copy` akan memotong tar menjadi 0 byte). Child `tar` terdaftar di [`crate::signals`].
fn extract_files(site_dir: &Path, tar: &Path) -> Result<(), Stop> {
    let name = tar
        .file_name()
        .ok_or_else(|| Stop::Err(format!("{}: bukan berkas", tar.display())))?;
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

/// Langkah tar `--with-public-files`/`--with-private-files` (dekripsi bila terenkripsi dan kunci ada).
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

/// `_new_site(...)` untuk restore: semua langkah sesudah validasi.
async fn new_site(
    sc: &SiteCtx<'_>,
    args: &RestoreArgs,
    sql: &Path,
    verbose: bool,
) -> Result<(), Stop> {
    let enable_scheduler = scheduler_enabled_before(sc);
    // `clear_site_locks()` + `make_site_dirs()`.
    let _ = std::fs::remove_dir_all(sc.site_dir.join("locks"));
    for d in [
        "public/files",
        "private/backups",
        "private/files",
        "locks",
        "logs",
    ] {
        let p = sc.site_dir.join(d);
        std::fs::create_dir_all(&p).map_err(io_stop(&p))?;
    }
    let _lock = FileLock::acquire(&sc.site_dir, "bench_new_site")?;
    let root = root_params(sc, args)?;
    setup_database(sc, &root, verbose)?;
    check_compatible_versions(sc);
    import_sql(sc, sql, verbose)?;
    let runner = SiteRunner::new(sc.opts).await?;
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
    let messages = post_import(&runner, &sc.site, apps, enable_scheduler).await?;
    for m in messages {
        println!("{m}");
    }
    // `is_scheduler_disabled()` (`cprint` alasan hanya di terminal).
    let disabled = sc.conf.truthy("disable_scheduler") || !enable_scheduler;
    if disabled && std::io::stdout().is_terminal() {
        if sc.conf.truthy("disable_scheduler") {
            println!("{}: frappe.conf.disable_scheduler is SET", sc.site);
        } else {
            println!("{}: SystemSettings.enable_scheduler is UNSET", sc.site);
        }
    }
    println!(
        "*** Scheduler is {} ***",
        if disabled { "disabled" } else { "enabled" }
    );
    Ok(())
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
    let _lock = FileLock::acquire(&sc.site_dir, "site_restore")?;
    let verbose = opts.verbose;
    let force = opts.force;
    let current = frappe_version(&opts.apps)?;
    let sql = resolve_path(&sc, &args.sql_file_path)?;
    let mut key = args.encryption_key.clone();
    if is_encrypted(&sql).map_err(io_stop(&sql))? {
        let k = get_encryption_key(key.as_deref(), &sc.conf, args.non_interactive)?;
        key = Some(k.clone());
        let _dec = Decrypted::new(&sql, &k)?;
        if !sql.exists() {
            println!("Decryption failed. Please provide a valid key and try again.");
            return Err(Stop::Exit(1));
        }
        validate(&sql, force, &current)?;
        new_site(&sc, args, &sql, verbose).await?;
    } else {
        validate(&sql, force, &current)?;
        new_site(&sc, args, &sql, verbose).await?;
    }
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
    Ok(())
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
        import_sql(&sc, &sql, verbose)?;
    } else {
        if !is_partial(&read_dump_header(&sql).map_err(io_stop(&sql))?) {
            return Err(full());
        }
        import_sql(&sc, &sql, verbose)?;
    }
    purge_site_cache(&runner, &site).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Dua `sed` `restore_database`: baris sandbox (dengan/tanpa `M`) dan `DEFINER` view dibuang, baris lain tetap.
    #[test]
    fn filter_baris_seperti_sed() {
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

    /// `__Auth` di mana saja (juga menyeberang batas potongan baca) pada berkas gzip dua member; paket OpenPGP.
    #[test]
    fn cari_auth_dan_enkripsi() {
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

    /// G3E-2: tar yang sudah berada di `<site>/<nama>` (juga lewat jalur ber-`..`) -> `SameFileError` dengan `repr`
    /// `shutil.copyfile`, berkas tidak tersentuh; tar di tempat lain disalin, salinan dihapus, aslinya utuh.
    #[test]
    fn extract_files_berkas_sama() {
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
                panic!("harus SameFileError");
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
            panic!("harus SameFileError");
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

    /// Penyaring impor: baris sandbox dibuang, baris panjang dan byte non-UTF-8 diteruskan apa adanya.
    #[test]
    fn feed_menyaring() {
        let input =
            b"/*M!999999\\- enable the sandbox mode */ \nINSERT INTO t VALUES ('\xff\xfe');\nlast"
                .to_vec();
        let mut out = Vec::new();
        feed(Box::new(std::io::Cursor::new(input)), &mut out).unwrap();
        assert_eq!(out, b"INSERT INTO t VALUES ('\xff\xfe');\nlast".to_vec());
    }
}
