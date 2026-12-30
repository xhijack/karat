//! Shared tools of the `doctor`, `execute`, and `db-console` tests (M6 S8): a temporary sites directory and the `karat`
//! binary.

#![allow(clippy::unwrap_used, dead_code)]

use serde_json::{Map, Value as Json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const SITE: &str = "karat.localhost";

pub fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A working directory, deleted on drop.
pub struct Work(pub PathBuf);

impl Work {
    pub fn new(tag: &str) -> Work {
        let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("m6s08-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("tmp")).unwrap();
        std::fs::create_dir_all(d.join("sites")).unwrap();
        Work(d)
    }

    pub fn sites(&self) -> PathBuf {
        self.0.join("sites")
    }

    /// `TMPDIR` of the `karat` process; it must be empty after the process is done.
    pub fn tmp(&self) -> PathBuf {
        self.0.join("tmp")
    }

    pub fn write_common(&self, conf: &Map<String, Json>) {
        write(&self.sites().join("common_site_config.json"), conf);
    }

    pub fn write_site(&self, site: &str, conf: &Map<String, Json>) {
        let dir = self.sites().join(site);
        std::fs::create_dir_all(&dir).unwrap();
        write(&dir.join("site_config.json"), conf);
    }

    /// `karat` on these working sites. The log is at level `debug`: at `info` a one-shot command hardly ever writes a
    /// log, so a log that goes to the wrong place would not be noticed (K-M6-21).
    pub fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_karat"));
        c.arg("--sites")
            .arg(self.sites())
            .arg("--apps")
            .arg(workspace().join("var/apps"))
            .args(args)
            .env("KARAT_DB_MAX_CONNECTIONS", "4")
            .env("RUST_LOG", "debug")
            .env("TMPDIR", self.tmp())
            .env_remove("FRAPPE_SITE")
            .env("KARAT_ASSETS", workspace().join("var/assets"))
            .stdin(Stdio::null());
        c
    }

    pub fn karat(&self, args: &[&str]) -> Out {
        output(&mut self.command(args))
    }

    pub fn tmp_empty(&self) -> bool {
        std::fs::read_dir(self.tmp()).unwrap().next().is_none()
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Out {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Out {
    /// There is a process log, and it is on stderr.
    pub fn logged(&self) -> bool {
        self.stderr
            .lines()
            .any(|l| l.starts_with("{\"timestamp\":"))
    }
}

pub fn output(cmd: &mut Command) -> Out {
    let out = cmd.output().unwrap();
    Out {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

fn write(path: &Path, conf: &Map<String, Json>) {
    std::fs::write(path, serde_json::to_string_pretty(conf).unwrap()).unwrap();
}

pub fn read(path: &Path) -> Map<String, Json> {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// (common_site_config, site_config) of the test site `KARAT_TEST_SITES`; `None` if DB tests are not requested.
pub fn test_site() -> Option<(Map<String, Json>, Map<String, Json>)> {
    let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("skipped: KARAT_TEST_SITES is not set");
        return None;
    };
    let sites = PathBuf::from(sites);
    if !workspace()
        .join("var/apps/frappe/frappe/__init__.py")
        .is_file()
        || karat_cli::mariadb::which("mariadb").is_none()
    {
        eprintln!("skipped: var/apps or the mariadb client not found");
        return None;
    }
    Some((
        read(&sites.join("common_site_config.json")),
        read(&sites.join(SITE).join("site_config.json")),
    ))
}
