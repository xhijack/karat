//! G4C-4 (K-M5-76, lane G4-fix-j): the CLI password prompt without a controlling terminal falls back to stdin like
//! Python's `getpass.unix_getpass` (`/dev/tty` fails, stdin is not a terminal -> `fallback_getpass`: `GetPassWarning`,
//! "Warning: Password input may be echoed.", prompt to stderr, one line of stdin; stdin exhausted -> `EOFError`), used
//! by upstream `frappe/commands/site.py:set_user_password` and
//! `frappe/database/mariadb/setup_db.py:get_root_connection`. Before G4-fix-j Karat (`rpassword::prompt_password`)
//! failed with "/dev/tty: No such device or address".
//!
//! The `karat` binary runs in a new session without a controlling terminal (`setsid -w`), without a DB:
//! `set-admin-password` with an empty stdin stops at `EOFError` before the DB connection; `drop-site --no-backup` with
//! the root password through a pipe reads the password and then fails to connect to a closed port (the `mariadb`
//! client, without writing anything).
//!
//! ```sh
//! cargo test -p karat-cli --test g4fixj_getpass
//! ```
//!
//! Skipped if `setsid` does not exist.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A temporary working directory below `target/` (not the root disk), deleted on drop.
struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Out {
    code: i32,
    stderr: String,
}

/// `setsid -w karat --sites <sites> [--apps var/apps] <args>` with `stdin` fed through a pipe.
fn karat_setsid(sites: &Path, args: &[&str], stdin: &str) -> Out {
    let mut cmd = Command::new("setsid");
    cmd.arg("-w")
        .arg(env!("CARGO_BIN_EXE_karat"))
        .arg("--sites")
        .arg(sites);
    let apps = workspace().join("var/apps");
    if apps.join("frappe/frappe/__init__.py").is_file() {
        cmd.arg("--apps").arg(apps);
    }
    let mut child = cmd
        .args(args)
        .env("KARAT_DB_MAX_CONNECTIONS", "1")
        .env("RUST_LOG", "warn")
        .env_remove("FRAPPE_SITE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    Out {
        code: out.status.code().unwrap_or(-1),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

fn have(bin: &str) -> bool {
    karat_cli::mariadb::which(bin).is_some()
}

#[test]
fn password_prompt_falls_back_to_stdin() {
    if !have("setsid") {
        eprintln!("skipped: setsid not found");
        return;
    }
    let w = Work(
        workspace()
            .join("target")
            .join(format!("g4fixj-getpass-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&w.0);
    let sites = w.0.join("sites");
    let site = "g4fixj.localhost";
    std::fs::create_dir_all(sites.join(site)).unwrap();
    // Port 9 is closed: any connection fails immediately, no DB is touched.
    std::fs::write(
        sites.join(site).join("site_config.json"),
        "{\n \"db_host\": \"127.0.0.1\",\n \"db_name\": \"_g4fixj_tidak_ada\",\n \"db_password\": \"x\",\n \
         \"db_port\": 9\n}",
    )
    .unwrap();
    std::fs::write(sites.join("common_site_config.json"), "{}").unwrap();
    let warned = |o: &Out, prompt: &str| {
        assert!(
            o.stderr.contains(
                "GetPassWarning: Can not control echo on the terminal.\nWarning: Password input may be echoed.\n"
            ) && o.stderr.contains(prompt)
                && !o.stderr.contains("/dev/tty"),
            "{}",
            o.stderr
        );
    };

    // stdin exhausted: EOFError (exit 1) after the prompt, before the DB.
    let o = karat_setsid(&sites, &["--site", site, "set-admin-password"], "");
    warned(&o, "Administrator's password for g4fixj.localhost: ");
    assert_eq!(o.code, 1, "{}", o.stderr);
    assert!(o.stderr.contains("EOFError"), "{}", o.stderr);

    // The root password from the pipe is read, then the `mariadb` client fails to connect (not a `/dev/tty` error).
    if have("mariadb") || have("mysql") {
        let o = karat_setsid(&sites, &["drop-site", site, "--no-backup"], "rahasia\n");
        warned(&o, "MySQL root password: ");
        assert_ne!(o.code, 0, "{}", o.stderr);
        assert!(sites.join(site).join("site_config.json").is_file());
    }
}
