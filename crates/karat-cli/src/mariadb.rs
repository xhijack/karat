//! Calls to the MariaDB client binaries for `karat backup`/`restore`/`partial-restore` (D-CLI-1, U6 a, M5-D15; cli.md
//! 2.1 item 4, 2.2 item 5).
//!
//! - Binaries are resolved like `shutil.which` (`frappe/database/__init__.py:get_command`): `mariadb-dump` and then
//!   `mysqldump` for the dump, `mariadb` and then `mysql` for the client; the name in error messages stays
//!   `mariadb-dump`/`mariadb`.
//! - The arguments [`get_command_args`] = the form of upstream's `get_command` (`--user`, `--socket` or
//!   `--host`/`--port` only if both are set, `--password`, then `--single-transaction --quick --lock-tables=false` for
//!   the dump or `--pager=less -SFX --safe-updates --no-auto-rehash` for the client, the DB name, `extra`).
//! - DEV-51: the password never goes into argv (upstream's `--password=<p>` is visible in `ps`). [`DefaultsFile`]
//!   writes a temporary option file with mode 0600 in a new private 0700 directory below the system temporary directory
//!   (G3E-3; deleted on drop and on SIGINT/SIGTERM/SIGHUP through [`crate::signals`]) and the real argv
//!   ([`ClientCommand::argv`]) = `--defaults-file=<file>` (must be the first option) + the upstream arguments without
//!   `--password=`. That file `!include`s the client's default option files (`/etc/my.cnf`, `/etc/mysql/my.cnf`,
//!   `$MYSQL_HOME/my.cnf`, `~/.my.cnf`, those that exist) and then puts the password at the end for all client groups,
//!   so the password wins over `password=` in `~/.my.cnf` like upstream's `--password=` argv (`--defaults-extra-file`
//!   is read before `~/.my.cnf`, so a password there would override it) and other global client options still apply.
//!   The password value is double-quoted with escapes for `\`, `"`, and newline ([`defaults_content`], G3E-1), so `#`,
//!   `'`, and `"` reach the client intact as with the upstream argv. The `--verbose` output keeps the upstream form
//!   with the password replaced by `**********` ([`ClientCommand::display`], `backups.py:take_dump` 501-502).
//! - All children (client, dump) run through [`crate::signals`] so that a signal kills them before the option file is
//!   deleted.
//! - Root SQL and site SQL (`setup_database`, table checks, helper tables) run through the same client binary with the
//!   SQL on stdin ([`run_sql`]), so `CREATE USER ... IDENTIFIED BY` is not visible in argv either.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Error of calling a client binary.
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

/// `shutil.which(name)`: the first executable file in `PATH`.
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

/// Kind of client binary (`get_command(dump=...)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// `mariadb-dump` or `mysqldump`.
    Dump,
    /// `mariadb` or `mysql`.
    Client,
}

impl Tool {
    /// The `bin_name` for error messages.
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

/// Connection parameters (`frappe.conf.db_socket/db_host/db_port`, user and password from the caller).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DbParams {
    pub user: String,
    pub password: Option<String>,
    pub socket: Option<String>,
    pub host: Option<String>,
    pub port: Option<String>,
}

impl DbParams {
    /// Site parameters from the merged config (`frappe.conf.db_user` falls back to `db_name` as in v16).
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

    /// Only the server address from the config (for the root connection `get_root_connection`).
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

/// `get_command(...)` for MariaDB: arguments in the upstream form (including `--password=`), without the binary name.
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

/// Python's `shlex.quote(s)`: empty -> `''`; without characters outside `[A-Za-z0-9_@%+=:,./-]` as is; otherwise in
/// single quotes with `'` as `'"'"'`.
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

/// Temporary option file for `--defaults-file` (DEV-51): `<TMPDIR>/karat-my-<random>/my.cnf`, a 0700 directory and a
/// 0600 file, both created exclusively; deleted on drop or on a signal ([`crate::signals::guarded`], G3E-3).
#[derive(Debug)]
pub struct DefaultsFile {
    path: PathBuf,
    _guard: crate::signals::Guard,
}

/// Option file groups that `mariadb`/`mysql` and `mariadb-dump`/`mysqldump` read.
const CLIENT_GROUPS: [&str; 7] = [
    "client",
    "client-mariadb",
    "mysql",
    "mariadb",
    "mariadb-client",
    "mysqldump",
    "mariadb-dump",
];

/// The existing default option files of the MariaDB client on Linux (in the client's read order).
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

/// Option file content: `!include` of the default files, then `password="<p>"` in every client group. The escapes
/// follow MariaDB's option file parser (`mysys/my_default.c`: `remove_end_comment` treats a `"` without `\` as the
/// closing quote, so a `#` after it becomes a comment; a quoted value is decoded with `\\`, `\"`, `\n`, `\r`, `\t`):
/// `\` first, then `"` (G3E-1) and newline. `'` inside double quotes needs no escape.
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

/// Creates `dir` (0700, fails if it exists) and then `path` (0600, `create_new`) with `content`; leftovers are deleted
/// on error.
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
    /// Writes the option file ([`defaults_content`]) in a new private directory below `std::env::temp_dir()`.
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

/// A client command ready to run: binary, upstream arguments, and credentials file.
#[derive(Debug)]
pub struct ClientCommand {
    pub bin: PathBuf,
    /// Arguments in the upstream form (with `--password=`), only for the masked display.
    pub upstream_args: Vec<String>,
    password: Option<String>,
    defaults: Option<DefaultsFile>,
}

impl ClientCommand {
    /// Resolves the binary and the credentials file ([`DefaultsFile`]). Binary missing -> [`MariaDbError::NotFound`]
    /// with the upstream `ExecutableNotFound` message (`purpose` = `take a backup`/`restore the database`).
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

    /// The real argv: `--defaults-file=<file>` and then the upstream arguments without the `--password=` made by
    /// [`get_command_args`]. A `--password=` of the user in the extra arguments is still passed on, and wins as
    /// upstream.
    pub fn argv(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.upstream_args.len() + 1);
        if let Some(d) = &self.defaults {
            out.push(format!("--defaults-file={}", d.path().display()));
        }
        let own = self.password.as_deref().and_then(|pw| {
            let arg = format!("--password={pw}");
            // The first one: extra arguments always come at the end.
            self.upstream_args.iter().position(|a| *a == arg)
        });
        out.extend(
            self.upstream_args
                .iter()
                .enumerate()
                .filter(|(i, _)| Some(*i) != own)
                .map(|(_, a)| a.clone()),
        );
        out
    }

    /// `<bin> <shlex.join(args)>` with `shlex.quote(password)` replaced by `**********` (the upstream print form), and
    /// also the user's password in the extra arguments.
    pub fn display(&self) -> String {
        let args: Vec<String> = self
            .upstream_args
            .iter()
            .map(|a| {
                password_option(a).map_or_else(|| shlex_quote(a), |opt| format!("{opt}{MASK}"))
            })
            .collect();
        let text = format!("{} {}", self.bin.display(), args.join(" "));
        mask(&text, self.password.as_deref())
    }

    /// A `std::process::Command` ready to spawn through [`crate::signals::spawn`] (the caller sets
    /// stdin/stdout/stderr). `low_priority` = `nice 10` (`execute_in_shell(low_priority=True)` -> `os.nice(10)`),
    /// through the `nice` binary if it exists.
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

/// Replacement of a password in the display.
const MASK: &str = "**********";

/// The part before the password if `arg` is a client password option with a value: `--password=x` (also
/// `--loose-password=x` and its abbreviations) or `-px`.
fn password_option(arg: &str) -> Option<&str> {
    let head = match arg.strip_prefix("--") {
        Some(long) => {
            let name = long.split_once('=')?.0;
            name.contains("pass").then_some(name.len() + 3)?
        }
        None => arg.starts_with("-p").then_some(2)?,
    };
    (arg.len() > head).then(|| &arg[..head])
}

/// `command.replace(shlex.quote(password), "*" * 10)`. A password that needs shell quotes makes upstream fail to mask
/// it (`shlex.join` quotes the whole `--password=...`, not only the password) and the password is printed; Karat also
/// replaces the raw password (DEV-51).
pub fn mask(text: &str, password: Option<&str>) -> String {
    match password.filter(|p| !p.is_empty()) {
        Some(pw) => text.replace(&shlex_quote(pw), MASK).replace(pw, MASK),
        None => text.to_owned(),
    }
}

/// Runs `sql` through the stdin of the client binary (`--batch --skip-column-names`, without `--safe-updates`) and
/// returns stdout. Used for root SQL (`DbManager`: `select user()`, `CREATE USER`, `DROP/CREATE DATABASE`, `GRANT`) and
/// small site SQL after an import. The child is registered in [`crate::signals`].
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

/// An SQL string literal for SQL that is sent through the client's stdin.
pub use karat_db::manager::sql_str;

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

    /// The form of upstream's `get_command` (cli.md 3.1): argument order, `--host`/`--port` only if both are present,
    /// the socket comes first, `extra` after the DB name.
    #[test]
    fn get_command_arguments() {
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
    fn shlex_matches_python() {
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

    /// Extra arguments of `db-console` reach the client intact, also a `--password=` of the user (upstream
    /// `command.extend(extra)`); only the one Karat makes moves to the option file. `display` masks both.
    #[test]
    fn user_password_is_forwarded() {
        let own = |password: Option<&str>, extra: &[&str]| {
            let extra: Vec<String> = extra.iter().map(|a| (*a).to_owned()).collect();
            let p = DbParams {
                password: password.map(str::to_owned),
                ..params()
            };
            ClientCommand {
                bin: "mariadb".into(),
                upstream_args: get_command_args(&p, "_3e18", &extra, Tool::Client),
                password: p.password,
                defaults: None,
            }
        };
        let extra = ["--user=root", "--password=rootpw", "-e", "select 1"];
        let cmd = own(Some("s3cr$t"), &extra);
        let argv = cmd.argv();
        assert!(
            argv.ends_with(
                &["_3e18".to_owned()]
                    .into_iter()
                    .chain(extra.map(str::to_owned))
                    .collect::<Vec<_>>()
            )
        );
        assert!(!argv.iter().any(|a| a.contains("s3cr$t")), "{argv:?}");
        let shown = cmd.display();
        assert!(
            !shown.contains("rootpw") && !shown.contains("s3cr"),
            "{shown}"
        );
        assert!(
            shown.ends_with("_3e18 --user=root --password=********** -e 'select 1'"),
            "{shown}"
        );

        // The user's password equals the site password: only one is dropped.
        let argv = own(Some("sama"), &["--password=sama"]).argv();
        assert_eq!(argv.last().map(String::as_str), Some("--password=sama"));
        assert_eq!(
            argv.iter().filter(|a| a.starts_with("--password=")).count(),
            1
        );
        // A site without a password: nothing is dropped.
        let argv = own(None, &["--password=x"]).argv();
        assert_eq!(argv.last().map(String::as_str), Some("--password=x"));

        for (arg, head) in [
            ("--password=x", Some("--password=")),
            ("--loose-password=x", Some("--loose-password=")),
            ("--password=", None),
            ("--password", None),
            ("-px", Some("-p")),
            ("-p", None),
            ("--pager=less", None),
            ("--port=1", None),
            ("select 1", None),
        ] {
            assert_eq!(password_option(arg), head, "{arg}");
        }
    }

    /// DEV-51: argv without the password, `--defaults-file` first, a 0600 file in a private 0700 directory below
    /// the temporary directory (G3E-3) with the escaped password (G3E-1); the file and directory are deleted on drop;
    /// the verbose display has the masked upstream form.
    #[test]
    fn credentials_not_in_argv() {
        use std::os::unix::fs::PermissionsExt;
        let mut p = params();
        p.password = Some("pw\"a\\b".into());
        let Ok(cmd) = ClientCommand::new(Tool::Dump, &p, "_3e18", &[], "take a backup") else {
            // The client binary is not on the test machine: only the pure part is tested.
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

    /// The password that the client reads from the option file = the original password (G3E-1), including `"` followed
    /// by `#` (which used to be cut off as a comment), `'#`, backslash, and spaces at the edges. Compared with
    /// `my_print_defaults` (the same option file parser as the client) if that binary exists.
    #[test]
    fn password_with_quote_and_hash_kept_whole() {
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
            // A double quote inside the value is always preceded by an odd number of backslashes.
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

    /// The password at the end after `!include`, for every client group.
    #[test]
    fn option_file_content() {
        let text = defaults_content(&[PathBuf::from("/etc/my.cnf")], "a\\b\nc");
        assert!(
            text.starts_with("!include /etc/my.cnf\n[client]\npassword=\"a\\\\b\\nc\"\n"),
            "{text}"
        );
        assert_eq!(text.matches("password=").count(), CLIENT_GROUPS.len());
        assert!(text.contains("[mysqldump]\n"));
    }

    #[test]
    fn mask_and_sql_literal() {
        assert_eq!(
            mask("x --password=abc y", Some("abc")),
            "x --password=********** y"
        );
        assert_eq!(mask("x", None), "x");
        assert_eq!(sql_str("a'b\\c"), "'a\\'b\\\\c'");
    }
}
