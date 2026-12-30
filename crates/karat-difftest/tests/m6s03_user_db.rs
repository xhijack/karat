//! G1B-3: `scripts/harness.sh: restore_karat_db` rejects the user's DB (`karat_uji`) before any connection, also
//! with `ALLOW_KARAT_DEV=1`. A rejection in `reset-db` alone is not enough: the fallback path of that function runs
//! `DROP DATABASE`, then `scripts/karat-env.sh`.
//!
//! No DB is touched, even if the guard is gone: the functions that open connections are replaced with recorders
//! after `harness.sh` is loaded, the working directory is temporary with a fake `scripts/karat-env.sh`, and `PATH`
//! starts with a fake `docker`, `mariadb`, and `mysql` that always fail.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("karat-user-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for sub in ["bin", "scripts", "sites/karat.localhost"] {
            std::fs::create_dir_all(d.join(sub)).unwrap();
        }
        std::fs::write(d.join("sites/karat.localhost/site_config.json"), "{}").unwrap();
        let dir = Dir(d);
        dir.script("scripts/karat-env.sh", "echo \"karat-env $KARAT_DB\" >>log");
        for tool in ["docker", "mariadb", "mysql"] {
            dir.script(
                &format!("bin/{tool}"),
                &format!("echo {tool} >>log\nexit 1"),
            );
        }
        dir
    }

    fn script(&self, name: &str, body: &str) {
        let p = self.0.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// `restore_karat_db DB` with a fast path that fails: status, stderr, and call trace.
    fn restore(&self, db: &str, allow_dev: bool) -> (bool, String, Vec<String>) {
        let log = self.0.join("log");
        std::fs::write(&log, "").unwrap();
        let harness = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/harness.sh")
            .canonicalize()
            .unwrap();
        let path = std::env::var("PATH").unwrap();
        let o = Command::new("bash")
            .arg("-c")
            .arg(
                "set -u; source \"$1\"
                 _mariadb_root() { echo \"sql $*\" >>log; echo 1; }
                 restore_db_fast() { echo \"fast $1\" >>log; return 1; }
                 flush_karat_redis() { echo redis >>log; }
                 reset_karat_files() { echo files >>log; }
                 restore_karat_db \"$2\" sites",
            )
            .arg("uji")
            .arg(harness)
            .arg(db)
            .current_dir(&self.0)
            .env(
                "PATH",
                format!("{}:{path}", self.0.join("bin").to_string_lossy()),
            )
            .env("ORACLE_DB_PORT", "1")
            .env("ALLOW_KARAT_DEV", if allow_dev { "1" } else { "0" })
            .env_remove("KARAT_SITE")
            .output()
            .unwrap();
        let log = std::fs::read_to_string(&log).unwrap();
        (
            o.status.success(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
            log.lines().map(str::to_owned).collect(),
        )
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn restore_karat_db_rejects_user_owned_db() {
    let dir = Dir::new();
    for db in ["karat_uji", "KARAT_UJI"] {
        for allow in [false, true] {
            let (ok, err, log) = dir.restore(db, allow);
            assert!(!ok, "{db} ALLOW_KARAT_DEV={allow}: {log:?}");
            assert!(err.contains("NOT-RUN"), "{err}");
            assert!(err.contains("belongs to the user"), "{err}");
            assert_eq!(log, Vec::<String>::new(), "{db}: before the connection");
        }
    }
    // Comparison: a harness DB does reach the fallback path that drops the DB, so it is the guard above that stops it.
    let (ok, err, log) = dir.restore("karat_ujicoba", false);
    assert!(ok, "{err}");
    assert!(log.iter().any(|l| l == "fast karat_ujicoba"), "{log:?}");
    assert!(
        log.iter()
            .any(|l| l.contains("DROP DATABASE IF EXISTS `karat_ujicoba`")),
        "{log:?}"
    );
    assert_eq!(log.last().unwrap(), "karat-env karat_ujicoba");
}

/// The lists in the script and in Rust must be equal; if only one is extended, the other guard leaks.
#[test]
fn user_db_list_same_in_script_and_rust() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/harness.sh");
    let s = std::fs::read_to_string(p).unwrap();
    let list = s
        .lines()
        .find_map(|l| l.strip_prefix("USER_DBS=\"")?.strip_suffix('"'))
        .expect("USER_DBS in scripts/harness.sh");
    assert_eq!(
        list.split(' ').collect::<Vec<_>>(),
        karat_difftest::dbdiff::USER_DBS
    );
}
