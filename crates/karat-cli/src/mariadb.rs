//! Pemanggilan biner client MariaDB untuk `karat backup`/`restore`/`partial-restore` (D-CLI-1, U6 a, M5-D15; cli.md
//! 2.1 butir 4, 2.2 butir 5).
//!
//! - Resolusi biner seperti `shutil.which` (`frappe/database/__init__.py:get_command`): `mariadb-dump` lalu
//!   `mysqldump` untuk dump, `mariadb` lalu `mysql` untuk client; nama untuk pesan galat tetap `mariadb-dump`/`mariadb`.
//! - Argumen [`get_command_args`] = bentuk upstream `get_command` (`--user`, `--socket` atau `--host`/`--port` hanya
//!   bila keduanya terisi, `--password`, lalu `--single-transaction --quick --lock-tables=false` untuk dump atau
//!   `--pager=less -SFX --safe-updates --no-auto-rehash` untuk client, nama DB, `extra`).
//! - DEV-51: password tidak pernah masuk argv (upstream `--password=<p>` terlihat di `ps`). [`DefaultsFile`] menulis
//!   berkas opsi sementara mode 0600 di direktori pribadi baru 0700 di bawah direktori sementara sistem (G3E-3; dihapus
//!   saat drop dan saat SIGINT/SIGTERM/SIGHUP lewat [`crate::signals`]) dan argv nyata ([`ClientCommand::argv`]) =
//!   `--defaults-file=<berkas>` (wajib opsi pertama) + argumen upstream tanpa `--password=`. Berkas itu meng-`!include`
//!   berkas opsi bawaan client (`/etc/my.cnf`, `/etc/mysql/my.cnf`, `$MYSQL_HOME/my.cnf`, `~/.my.cnf`, yang ada) lalu
//!   menaruh password di akhir untuk semua grup client, jadi password menang atas `password=` di `~/.my.cnf` seperti
//!   `--password=` argv upstream (`--defaults-extra-file` dibaca sebelum `~/.my.cnf`, sehingga password di sana akan
//!   menimpanya) dan opsi client global lain tetap berlaku. Nilai password dikutip ganda dengan escape `\`, `"`, dan
//!   baris baru ([`defaults_content`], G3E-1), jadi `#`, `'`, dan `"` sampai ke client utuh seperti argv upstream.
//!   Keluaran `--verbose` tetap bentuk upstream dengan password diganti `**********` ([`ClientCommand::display`],
//!   `backups.py:take_dump` 501-502).
//! - Semua child (client, dump) dijalankan lewat [`crate::signals`] supaya sinyal mematikannya sebelum berkas opsi
//!   dihapus.
//! - SQL root dan SQL site (`setup_database`, cek tabel, tabel bantu) dijalankan lewat biner client yang sama dengan
//!   SQL di stdin ([`run_sql`]), jadi `CREATE USER ... IDENTIFIED BY` juga tidak terlihat di argv.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Galat pemanggilan biner client.
#[derive(Debug)]
pub enum MariaDbError {
    /// `frappe.ExecutableNotFound` (`"{} not found in PATH! This is required to take a backup."`).
    NotFound(String),
    Io {
        context: String,
        source: std::io::Error,
    },
    /// `frappe.CommandFailedError("Command failed", out, err)`.
    Failed {
        command: String,
        code: i32,
        stderr: String,
    },
}

impl std::fmt::Display for MariaDbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MariaDbError::NotFound(msg) => f.write_str(msg),
            MariaDbError::Io { context, source } => write!(f, "{context}: {source}"),
            MariaDbError::Failed {
                command,
                code,
                stderr,
            } => write!(f, "Command failed: {command} (exit {code}): {stderr}"),
        }
    }
}

impl std::error::Error for MariaDbError {}

impl MariaDbError {
    pub(crate) fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        MariaDbError::Io {
            context: context.into(),
            source,
        }
    }
}

/// `shutil.which(name)`: berkas yang bisa dieksekusi pertama di `PATH`.
pub fn which(name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| {
            std::fs::metadata(p)
                .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        })
}

/// Jenis biner client (`get_command(dump=...)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// `mariadb-dump` atau `mysqldump`.
    Dump,
    /// `mariadb` atau `mysql`.
    Client,
}

impl Tool {
    /// `bin_name` untuk pesan galat.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Dump => "mariadb-dump",
            Tool::Client => "mariadb",
        }
    }

    /// `which("mariadb-dump") or which("mysqldump")` / `which("mariadb") or which("mysql")`.
    pub fn resolve(self) -> Option<PathBuf> {
        match self {
            Tool::Dump => which("mariadb-dump").or_else(|| which("mysqldump")),
            Tool::Client => which("mariadb").or_else(|| which("mysql")),
        }
    }
}

/// Parameter koneksi (`frappe.conf.db_socket/db_host/db_port`, user dan password pemanggil).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DbParams {
    pub user: String,
    pub password: Option<String>,
    pub socket: Option<String>,
    pub host: Option<String>,
    pub port: Option<String>,
}

impl DbParams {
    /// Parameter site dari config gabungan (`frappe.conf.db_user` jatuh ke `db_name` seperti v16).
    pub fn for_site(conf: &karat_core::config::SiteConfig) -> DbParams {
        let user = conf
            .db_user()
            .or_else(|| conf.db_name())
            .unwrap_or_default()
            .to_owned();
        DbParams {
            user,
            password: conf.db_password().map(str::to_owned),
            ..DbParams::server(conf)
        }
    }

    /// Hanya alamat server dari config (untuk koneksi root `get_root_connection`).
    pub fn server(conf: &karat_core::config::SiteConfig) -> DbParams {
        DbParams {
            user: String::new(),
            password: None,
            socket: conf
                .db_socket()
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            host: Some(conf.db_host().to_owned()),
            port: Some(conf.db_port().to_string()),
        }
    }
}

/// `get_command(...)` MariaDB: argumen bentuk upstream (termasuk `--password=`), tanpa nama biner.
pub fn get_command_args(p: &DbParams, db_name: &str, extra: &[String], tool: Tool) -> Vec<String> {
    let mut command = vec![format!("--user={}", p.user)];
    match (&p.socket, &p.host, &p.port) {
        (Some(socket), _, _) if !socket.is_empty() => command.push(format!("--socket={socket}")),
        (_, Some(host), Some(port)) if !host.is_empty() && !port.is_empty() => {
            command.push(format!("--host={host}"));
            command.push(format!("--port={port}"));
        }
        _ => {}
    }
    if let Some(pw) = p.password.as_deref().filter(|s| !s.is_empty()) {
        command.push(format!("--password={pw}"));
    }
    match tool {
        Tool::Dump => command
            .extend(["--single-transaction", "--quick", "--lock-tables=false"].map(str::to_owned)),
        Tool::Client => command
            .extend(["--pager=less -SFX", "--safe-updates", "--no-auto-rehash"].map(str::to_owned)),
    }
    if !db_name.is_empty() {
        command.push(db_name.to_owned());
    }
    command.extend(extra.iter().cloned());
    command
}

/// `shlex.quote(s)` Python: kosong -> `''`; tanpa karakter di luar `[A-Za-z0-9_@%+=:,./-]` apa adanya; selain itu
/// dikutip tunggal dengan `'` menjadi `'"'"'`.
pub fn shlex_quote(s: &str) -> String {
    if s.is_empty() {
        return "''".to_owned();
    }
    let safe = s
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_@%+=:,./-".contains(&b));
    if safe {
        return s.to_owned();
    }
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

/// `shlex.join(args)`.
pub fn shlex_join(args: &[String]) -> String {
    args.iter()
        .map(|a| shlex_quote(a))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Berkas opsi sementara untuk `--defaults-file` (DEV-51): `<TMPDIR>/karat-my-<acak>/my.cnf`, direktori 0700 dan
/// berkas 0600, keduanya dibuat eksklusif; dihapus saat drop atau saat sinyal ([`crate::signals::guarded`], G3E-3).
#[derive(Debug)]
pub struct DefaultsFile {
    path: PathBuf,
    _guard: crate::signals::Guard,
}

/// Grup berkas opsi yang dibaca `mariadb`/`mysql` dan `mariadb-dump`/`mysqldump`.
const CLIENT_GROUPS: [&str; 7] = [
    "client",
    "client-mariadb",
    "mysql",
    "mariadb",
    "mariadb-client",
    "mysqldump",
    "mariadb-dump",
];

/// Berkas opsi bawaan client MariaDB di Linux (urutan baca client) yang ada.
fn default_option_files() -> Vec<PathBuf> {
    let mut files = vec![
        PathBuf::from("/etc/my.cnf"),
        PathBuf::from("/etc/mysql/my.cnf"),
    ];
    if let Some(home) = std::env::var_os("MYSQL_HOME") {
        files.push(PathBuf::from(home).join("my.cnf"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        files.push(PathBuf::from(home).join(".my.cnf"));
    }
    files.into_iter().filter(|p| p.is_file()).collect()
}

/// Isi berkas opsi: `!include` berkas bawaan, lalu `password="<p>"` di setiap grup client. Escape mengikuti parser
/// berkas opsi MariaDB (`mysys/my_default.c`: `remove_end_comment` menganggap `"` tanpa `\` sebagai penutup kutip,
/// sehingga `#` sesudahnya menjadi komentar; nilai berkutip dibuka dengan `\\`, `\"`, `\n`, `\r`, `\t`): `\` lebih
/// dulu, lalu `"` (G3E-1) dan baris baru. `'` di dalam kutip ganda tidak perlu di-escape.
pub fn defaults_content(includes: &[PathBuf], password: &str) -> String {
    let escaped = password
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t");
    let mut out = String::new();
    for f in includes {
        out.push_str(&format!("!include {}\n", f.display()));
    }
    for g in CLIENT_GROUPS {
        out.push_str(&format!("[{g}]\npassword=\"{escaped}\"\n"));
    }
    out
}

/// Buat `dir` (0700, gagal bila sudah ada) lalu `path` (0600, `create_new`) berisi `content`; pada galat sisa dihapus.
fn write_private(dir: &Path, path: &Path, content: &str) -> Result<(), MariaDbError> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(dir)
        .map_err(|e| MariaDbError::io(dir.display().to_string(), e))?;
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut f| f.write_all(content.as_bytes()));
    if let Err(e) = written {
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_dir(dir);
        return Err(MariaDbError::io(path.display().to_string(), e));
    }
    Ok(())
}

impl DefaultsFile {
    /// Tulis berkas opsi ([`defaults_content`]) di direktori pribadi baru di bawah `std::env::temp_dir()`.
    pub fn create(password: &str) -> Result<DefaultsFile, MariaDbError> {
        let name = karat_core::random::generate_hash(16)
            .map_err(|e| MariaDbError::io("defaults-file", std::io::Error::other(e)))?;
        let dir = std::env::temp_dir().join(format!("karat-my-{name}"));
        let path = dir.join("my.cnf");
        let content = defaults_content(&default_option_files(), password);
        let (d, p) = (dir.clone(), path.clone());
        let ((), guard) = crate::signals::guarded(
            || write_private(&dir, &path, &content),
            move || {
                let _ = std::fs::remove_file(&p);
                let _ = std::fs::remove_dir(&d);
            },
        )?;
        Ok(DefaultsFile {
            path,
            _guard: guard,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Perintah client siap jalan: biner, argumen upstream, dan berkas kredensial.
#[derive(Debug)]
pub struct ClientCommand {
    pub bin: PathBuf,
    /// Argumen bentuk upstream (dengan `--password=`), hanya untuk tampilan bertopeng.
    pub upstream_args: Vec<String>,
    password: Option<String>,
    defaults: Option<DefaultsFile>,
}

impl ClientCommand {
    /// Resolusi biner dan berkas kredensial ([`DefaultsFile`]). Biner tidak ada -> [`MariaDbError::NotFound`] dengan
    /// pesan `ExecutableNotFound` upstream (`purpose` = `take a backup`/`restore the database`).
    pub fn new(
        tool: Tool,
        p: &DbParams,
        db_name: &str,
        extra: &[String],
        purpose: &str,
    ) -> Result<ClientCommand, MariaDbError> {
        let bin = tool.resolve().ok_or_else(|| {
            MariaDbError::NotFound(format!(
                "{} not found in PATH! This is required to {purpose}.",
                tool.name()
            ))
        })?;
        let password = p.password.clone().filter(|s| !s.is_empty());
        let defaults = match &password {
            Some(pw) => Some(DefaultsFile::create(pw)?),
            None => None,
        };
        Ok(ClientCommand {
            bin,
            upstream_args: get_command_args(p, db_name, extra, tool),
            password,
            defaults,
        })
    }

    /// argv nyata: `--defaults-file=<berkas>` lalu argumen upstream tanpa `--password=`.
    pub fn argv(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.upstream_args.len() + 1);
        if let Some(d) = &self.defaults {
            out.push(format!("--defaults-file={}", d.path().display()));
        }
        out.extend(
            self.upstream_args
                .iter()
                .filter(|a| !a.starts_with("--password="))
                .cloned(),
        );
        out
    }

    /// `<bin> <shlex.join(args)>` dengan `shlex.quote(password)` diganti `**********` (bentuk cetak upstream).
    pub fn display(&self) -> String {
        let text = format!("{} {}", self.bin.display(), shlex_join(&self.upstream_args));
        mask(&text, self.password.as_deref())
    }

    /// `std::process::Command` siap spawn lewat [`crate::signals::spawn`] (stdin/stdout/stderr diatur pemanggil).
    /// `low_priority` = `nice 10` (`execute_in_shell(low_priority=True)` -> `os.nice(10)`), lewat biner `nice` bila ada.
    pub fn command(&self, low_priority: bool) -> Command {
        let mut cmd = match which("nice").filter(|_| low_priority) {
            Some(nice) => {
                let mut c = Command::new(nice);
                c.arg("-n").arg("10").arg(&self.bin);
                c
            }
            None => Command::new(&self.bin),
        };
        cmd.args(self.argv());
        cmd
    }
}

/// `command.replace(shlex.quote(password), "*" * 10)`. Password yang butuh kutip shell membuat upstream gagal menopeng
/// (`shlex.join` mengutip seluruh `--password=...`, bukan password saja) dan password tercetak; Karat juga mengganti
/// password mentah (DEV-51).
pub fn mask(text: &str, password: Option<&str>) -> String {
    match password.filter(|p| !p.is_empty()) {
        Some(pw) => text
            .replace(&shlex_quote(pw), "**********")
            .replace(pw, "**********"),
        None => text.to_owned(),
    }
}

/// Jalankan `sql` lewat stdin biner client (`--batch --skip-column-names`, tanpa `--safe-updates`), kembalikan
/// stdout. Dipakai untuk SQL root (`DbManager`: `select user()`, `CREATE USER`, `DROP/CREATE DATABASE`, `GRANT`) dan
/// SQL site kecil sesudah impor. Child terdaftar di [`crate::signals`].
pub fn run_sql(p: &DbParams, db_name: Option<&str>, sql: &str) -> Result<String, MariaDbError> {
    let bin = Tool::Client.resolve().ok_or_else(|| {
        MariaDbError::NotFound(
            "mariadb not found in PATH! This is required to restore the database.".to_owned(),
        )
    })?;
    let password = p.password.clone().filter(|s| !s.is_empty());
    let defaults = match &password {
        Some(pw) => Some(DefaultsFile::create(pw)?),
        None => None,
    };
    let mut cmd = Command::new(&bin);
    if let Some(d) = &defaults {
        cmd.arg(format!("--defaults-file={}", d.path().display()));
    }
    cmd.arg(format!("--user={}", p.user));
    match (&p.socket, &p.host, &p.port) {
        (Some(socket), _, _) if !socket.is_empty() => {
            cmd.arg(format!("--socket={socket}"));
        }
        (_, Some(host), Some(port)) if !host.is_empty() && !port.is_empty() => {
            cmd.arg(format!("--host={host}"))
                .arg(format!("--port={port}"));
        }
        _ => {}
    }
    cmd.args(["--batch", "--skip-column-names"]);
    if let Some(db) = db_name {
        cmd.arg(db);
    }
    let out = crate::signals::output(&mut cmd, Some(sql.as_bytes()))
        .map_err(|e| MariaDbError::io(bin.display().to_string(), e))?;
    drop(defaults);
    if !out.status.success() {
        return Err(MariaDbError::Failed {
            command: format!("{} --user={} ...", bin.display(), p.user),
            code: out.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Literal string SQL bergaya `'...'` (escape `\` dan `'`), untuk SQL yang dikirim lewat stdin client.
pub fn sql_str(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn params() -> DbParams {
        DbParams {
            user: "_3e18".into(),
            password: Some("s3cr$t".into()),
            socket: None,
            host: Some("db".into()),
            port: Some("3306".into()),
        }
    }

    /// Bentuk `get_command` upstream (cli.md 3.1): urutan argumen, `--host`/`--port` hanya bila keduanya ada,
    /// socket didahulukan, `extra` sesudah nama DB.
    #[test]
    fn argumen_get_command() {
        let args = get_command_args(&params(), "_3e18", &["tabKT Simple".into()], Tool::Dump);
        assert_eq!(
            args,
            [
                "--user=_3e18",
                "--host=db",
                "--port=3306",
                "--password=s3cr$t",
                "--single-transaction",
                "--quick",
                "--lock-tables=false",
                "_3e18",
                "tabKT Simple"
            ]
        );
        let mut p = params();
        p.socket = Some("/run/mysqld.sock".into());
        p.password = None;
        let args = get_command_args(&p, "x", &[], Tool::Client);
        assert_eq!(
            args,
            [
                "--user=_3e18",
                "--socket=/run/mysqld.sock",
                "--pager=less -SFX",
                "--safe-updates",
                "--no-auto-rehash",
                "x"
            ]
        );
        let mut p = params();
        p.port = None;
        let args = get_command_args(&p, "x", &[], Tool::Client);
        assert!(!args.iter().any(|a| a.starts_with("--host")), "{args:?}");
    }

    #[test]
    fn shlex_seperti_python() {
        assert_eq!(shlex_quote(""), "''");
        assert_eq!(shlex_quote("tabToDo"), "tabToDo");
        assert_eq!(shlex_quote("--lock-tables=false"), "--lock-tables=false");
        assert_eq!(shlex_quote("tabKT Simple"), "'tabKT Simple'");
        assert_eq!(shlex_quote("a'b"), "'a'\"'\"'b'");
        assert_eq!(shlex_quote("s3cr$t"), "'s3cr$t'");
        assert_eq!(
            shlex_join(&["a b".into(), "c".into()]),
            "'a b' c".to_owned()
        );
    }

    /// DEV-51: argv tanpa password, `--defaults-file` pertama, berkas 0600 di direktori pribadi 0700 di bawah
    /// direktori sementara (G3E-3) berisi password ter-escape (G3E-1); berkas dan direktori terhapus saat drop;
    /// tampilan verbose bentuk upstream bertopeng.
    #[test]
    fn kredensial_tidak_di_argv() {
        use std::os::unix::fs::PermissionsExt;
        let mut p = params();
        p.password = Some("pw\"a\\b".into());
        let Ok(cmd) = ClientCommand::new(Tool::Dump, &p, "_3e18", &[], "take a backup") else {
            // Biner client tidak ada di mesin uji: hanya bagian murni yang diuji.
            return;
        };
        let argv = cmd.argv();
        assert!(argv[0].starts_with("--defaults-file="), "{argv:?}");
        assert!(!argv.iter().any(|a| a.contains("pw\"a")), "{argv:?}");
        let path = PathBuf::from(argv[0].trim_start_matches("--defaults-file="));
        let dir = path.parent().unwrap().to_owned();
        assert_eq!(
            dir.parent(),
            Some(std::env::temp_dir().as_path()),
            "{path:?}"
        );
        assert!(
            dir.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("karat-my-")
        );
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&path), 0o600);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.ends_with("[mariadb-dump]\npassword=\"pw\\\"a\\\\b\"\n"),
            "{text}"
        );
        let shown = cmd.display();
        assert!(shown.contains("--password=**********"), "{shown}");
        assert!(!shown.contains("pw\"a"), "{shown}");
        drop(cmd);
        assert!(!path.exists());
        assert!(!dir.exists());
    }

    /// Password yang dibaca client dari berkas opsi = password asli (G3E-1), termasuk `"` diikuti `#` (sebelumnya
    /// terpotong menjadi komentar), `'#`, backslash, dan spasi di tepi. Dibandingkan dengan `my_print_defaults` (parser
    /// berkas opsi client yang sama) bila biner ada.
    #[test]
    fn password_kutip_dan_pagar_utuh() {
        let cases = [
            "kt\"#pw85",
            "kt'#pw85",
            "a\"b#c",
            "ab \"#",
            "\"#'#\\\"",
            "x\\\"#\\",
            "#awal",
            " tepi ",
            "'\"'",
            "\\#",
        ];
        for pw in cases {
            let text = defaults_content(&[], pw);
            let line = text.lines().nth(1).unwrap();
            let inner = &line["password=\"".len()..line.len() - 1];
            // Kutip ganda di dalam nilai selalu didahului backslash ganjil.
            let mut prev_bs = 0;
            for c in inner.chars() {
                if c == '"' {
                    assert_eq!(prev_bs % 2, 1, "{pw:?} -> {line}");
                }
                prev_bs = if c == '\\' { prev_bs + 1 } else { 0 };
            }
        }
        let Some(mpd) = which("my_print_defaults") else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("karat-g3fixj-mpd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("t.cnf");
        for pw in cases {
            std::fs::write(&file, defaults_content(&[], pw)).unwrap();
            let read = |extra: &[&str]| {
                let out = Command::new(&mpd)
                    .args(extra)
                    .arg(format!("--defaults-file={}", file.display()))
                    .arg("client")
                    .output()
                    .unwrap();
                String::from_utf8_lossy(&out.stdout).into_owned()
            };
            let mut got = read(&[]);
            if got.contains("--password=*****") {
                got = read(&["--show"]);
            }
            assert_eq!(got, format!("--password={pw}\n"), "{pw:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Password di akhir sesudah `!include`, untuk setiap grup client.
    #[test]
    fn isi_berkas_opsi() {
        let text = defaults_content(&[PathBuf::from("/etc/my.cnf")], "a\\b\nc");
        assert!(
            text.starts_with("!include /etc/my.cnf\n[client]\npassword=\"a\\\\b\\nc\"\n"),
            "{text}"
        );
        assert_eq!(text.matches("password=").count(), CLIENT_GROUPS.len());
        assert!(text.contains("[mysqldump]\n"));
    }

    #[test]
    fn topeng_dan_literal_sql() {
        assert_eq!(
            mask("x --password=abc y", Some("abc")),
            "x --password=********** y"
        );
        assert_eq!(mask("x", None), "x");
        assert_eq!(sql_str("a'b\\c"), "'a\\'b\\\\c'");
    }
}
