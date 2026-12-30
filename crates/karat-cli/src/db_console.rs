//! `karat db-console` (alias `mariadb`; FR-CLI-13, DEV-51): the MariaDB client with the site credentials
//! (`frappe/commands/utils.py:database`, `mariadb`, `_enter_console`).
//!
//! Upstream replaces its process with `os.execv(bin, [bin, "--password=<p>", ...])`. Karat runs the client as a child
//! so that the 0600 option file that holds the password ([`crate::mariadb::DefaultsFile`]) can be deleted afterwards:
//!
//! - exit code = the client's code, or 128 + the signal number if a signal killed the client;
//! - the parent ignores SIGINT while the client is alive (the client uses it to cancel a query);
//! - SIGTERM, SIGHUP, and SIGQUIT are passed on to the client, which gets [`GRACE`] to restore the terminal and exit;
//!   after that SIGKILL. The option file is deleted on every path;
//! - a signal that was already ignored at start (`nohup`) stays ignored, by `karat` and by the client.
//!
//! The client writes the query history to `sites/<site>/logs/mariadb_console.log` as upstream; its content can be
//! sensitive.

use crate::mariadb::{ClientCommand, DbParams, Tool};
use crate::signals::{self, Registry, Sig};
use crate::{CliError, GlobalOpts, get_site, get_sites};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::time::Duration;
use tokio::signal::unix::{Signal, SignalKind, signal};

/// Arguments of `karat db-console`.
#[derive(clap::Args, Debug, Clone, Default)]
pub struct DbConsoleArgs {
    /// Arguments for the MariaDB client, e.g. `-e "select 1"`. Write options with the same name as a Karat option after
    /// `--`.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    pub extra_args: Vec<String>,
}

/// Time for the client to exit by itself after a signal is passed on.
const GRACE: Duration = Duration::from_secs(3);

/// The running client; kept apart from the global registry so that SIGINT does not kill it.
static CHILD: Mutex<Registry> = Mutex::new(Registry::new());

/// `karat db-console`.
pub async fn db_console(opts: &GlobalOpts, args: DbConsoleArgs) -> anyhow::Result<()> {
    let sites = get_sites(opts)?;
    let site = get_site(&sites)?;
    if !karat_db::site_exists(&opts.sites, site) {
        return Err(CliError::IncorrectSitePath(site.to_owned()).into());
    }
    let conf = karat_core::config::site_config(&opts.sites, Some(site))?;
    if let Some(other) = conf
        .str("db_type")
        .filter(|t| !matches!(*t, "" | "mariadb"))
    {
        anyhow::bail!("db_type {other} is not supported: Karat only uses MariaDB (D3)");
    }
    let db_name = conf
        .db_name()
        .ok_or_else(|| anyhow::anyhow!("db_name is missing from the config of site {site}"))?;
    let history = history_file(&opts.sites, site)?;
    // Installed before the option file is written, so there is no moment when a signal can leave it on disk.
    let mut caught = Caught::install()?;
    let client = ClientCommand::new(
        Tool::Client,
        &DbParams::for_site(&conf),
        db_name,
        &args.extra_args,
        "access the console",
    )?;
    if opts.verbose {
        eprintln!("{}", client.display());
    }
    let mut child = signals::spawn_in(
        &CHILD,
        client.command(false).env("MYSQL_HISTFILE", &history),
    )?;
    let pid = child.pid();
    let mut waiting = tokio::task::spawn_blocking(move || child.wait());
    let code = tokio::select! {
        status = &mut waiting => exit_code(status??),
        (name, number) = caught.stop() => {
            forward(name, pid);
            match tokio::time::timeout(GRACE, &mut waiting).await {
                Ok(status) => exit_code(status??),
                Err(_) => {
                    drop(signals::fire(&CHILD, Sig::Term));
                    128 + number
                }
            }
        }
    };
    drop(client);
    signals::exit(code)
}

/// Signals that `karat` catches while the client is alive. `None`: the signal was already ignored at start. Catching it
/// would undo `nohup`, and the client inherits that ignore as it does through `os.execv`.
struct Caught {
    int: Option<Signal>,
    hup: Option<Signal>,
    quit: Option<Signal>,
    term: Option<Signal>,
}

impl Caught {
    fn install() -> std::io::Result<Caught> {
        let ignored = std::fs::read_to_string("/proc/self/status")
            .map(|s| signals::sig_ignored(&s))
            .unwrap_or(0);
        let catch = |kind: SignalKind| {
            if ignored & (1u64 << (kind.as_raw_value() - 1)) == 0 {
                signal(kind).map(Some)
            } else {
                Ok(None)
            }
        };
        Ok(Caught {
            int: catch(SignalKind::interrupt())?,
            hup: catch(SignalKind::hangup())?,
            quit: catch(SignalKind::quit())?,
            term: catch(SignalKind::terminate())?,
        })
    }

    /// Waits for a signal that ends the session: its name and number. SIGINT belongs to the client.
    async fn stop(&mut self) -> (&'static str, i32) {
        loop {
            tokio::select! {
                () = recv(&mut self.int) => {}
                () = recv(&mut self.hup) => return ("HUP", 1),
                () = recv(&mut self.quit) => return ("QUIT", 3),
                () = recv(&mut self.term) => return ("TERM", 15),
            }
        }
    }
}

async fn recv(stream: &mut Option<Signal>) {
    if let Some(s) = stream
        && s.recv().await.is_some()
    {
        return;
    }
    std::future::pending().await
}

/// Sends a signal to the client. The standard library can only SIGKILL without `unsafe`; the built-in `kill` of
/// `/bin/sh` needs no extra package. If it fails, the client is killed after [`GRACE`].
fn forward(name: &str, pid: u32) {
    let _ = Command::new("/bin/sh")
        .args(["-c", "kill -s \"$1\" \"$2\"", "sh", name])
        .arg(pid.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Exit code as in a shell.
fn exit_code(status: ExitStatus) -> i32 {
    status
        .code()
        .or_else(|| status.signal().map(|n| 128 + n))
        .unwrap_or(1)
}

/// `os.path.abspath(get_site_path("logs", "mariadb_console.log"))`; the `logs` directory is created if it does not
/// exist.
fn history_file(sites: &Path, site: &str) -> Result<PathBuf, CliError> {
    let dir = sites.join(site).join("logs");
    let io = |source| CliError::Io {
        path: dir.clone(),
        source,
    };
    std::fs::create_dir_all(&dir).map_err(io)?;
    let abs = std::path::absolute(&dir).map_err(io)?;
    Ok(abs.join("mariadb_console.log"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{Cli, Command};
    use clap::Parser;

    fn extra(args: &[&str]) -> (GlobalOpts, Vec<String>) {
        let cli = Cli::try_parse_from(args).unwrap();
        let Command::DbConsole(a) = cli.command else {
            panic!("not db-console");
        };
        (cli.global, a.extra_args)
    }

    /// Arguments after the command name are passed on as is (`EXTRA_ARGS_CTX`), also through the `mariadb` alias.
    #[test]
    fn arguments_are_forwarded() {
        for name in ["db-console", "mariadb"] {
            let (g, a) = extra(&["karat", "--site", "s", name, "-N", "-e", "select 2"]);
            assert_eq!(g.site.as_deref(), Some("s"));
            assert_eq!(a, ["-N", "-e", "select 2"]);
        }
        let (g, a) = extra(&["karat", "db-console", "--site", "s", "--batch"]);
        assert_eq!((g.site.as_deref(), a.len()), (Some("s"), 1));
        let (g, a) = extra(&["karat", "db-console", "--", "--verbose"]);
        assert!(!g.verbose);
        assert_eq!(a, ["--verbose"]);
    }

    #[test]
    fn client_exit_code() {
        assert_eq!(exit_code(ExitStatus::from_raw(0)), 0);
        assert_eq!(exit_code(ExitStatus::from_raw(1 << 8)), 1);
        assert_eq!(exit_code(ExitStatus::from_raw(9)), 137);
    }
}
