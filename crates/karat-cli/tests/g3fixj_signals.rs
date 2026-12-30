//! Integration tests of G3E-3 and G3E-1 (K-M5-53; review-g3 items E3, E6) through the `karat` binary with fake client
//! binaries in `PATH` (`mariadb`/`mariadb-dump` that record argv and then `exec sleep`), so the child to kill is real.
//!
//! - `encrypted_restore_signals` (without a DB; needs `gpg`): `karat restore <f>-enc.sql.gz --force` with the DB
//!   password `kt"#pw'#x`; while the first `mariadb` child (`_is_scheduler_enabled`) runs, the plaintext is in `<f>`
//!   and the original in `<f>.gpg`, and the option file `<TMPDIR>/karat-my-<random>/my.cnf` (directory 0700, file 0600,
//!   outside the site directory) holds the escaped password, which `my_print_defaults` reads intact (if it exists).
//!   Then SIGINT/SIGTERM/SIGHUP to `karat`: exit 1 + `\nAborted!` on stderr (click) / 143 / 129, the child is dead,
//!   `<f>` is encrypted again (8c0d), without `<f>.gpg` and plaintext, the option directory is deleted.
//! - `backup_and_partial_restore_signals` (needs `KARAT_TEST_SITES` and `gpg`): SIGTERM to `karat backup` with a fake
//!   `mariadb-dump` (child dead, option file deleted, the partial backup file stays as upstream), and SIGHUP to an
//!   encrypted `partial-restore` with a fake `mariadb` in the import step (the `.gpg` file is put back).
//!
//! Signals are sent with the `kill` binary; `karat` runs through `env --default-signal=INT,TERM,HUP,QUIT` if available,
//! because a background shell passes on an ignored SIGINT (and `karat` respects that, like Python).
//!
//! ```text
//! cargo test -p karat-cli --test g3fixj_signals
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5g33 cargo test -p karat-cli --test g3fixj_signals
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const KEY: &str = "kt-g3fixj-kunci";
const DB_PASSWORD: &str = "kt\"#pw'#x";

fn have(bin: &str) -> bool {
    karat_cli::mariadb::which(bin).is_some()
}

/// A working directory; deleted on drop, along with any fake child that is left.
struct Work(PathBuf);

impl Work {
    fn new(tag: &str) -> Work {
        let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("g3fixj-sig-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("bin")).unwrap();
        std::fs::create_dir_all(d.join("tmp")).unwrap();
        Work(d)
    }

    fn mark(&self) -> PathBuf {
        self.0.join("mark.log")
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        for (pid, _) in marks(&self.mark()) {
            let _ = Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .stderr(Stdio::null())
                .status();
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Fake binary: records `<pid> <argv>` and then becomes `sleep 120` (same pid).
fn fake(w: &Work, name: &str) {
    let p = w.0.join("bin").join(name);
    std::fs::write(
        &p,
        format!(
            "#!/bin/sh\necho \"$$ $*\" >> '{}'\nexec sleep 120\n",
            w.mark().display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn marks(path: &Path) -> Vec<(u32, String)> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (pid, args) = l.split_once(' ')?;
            Some((pid.parse().ok()?, args.to_owned()))
        })
        .collect()
}

/// A `karat` process that is killed on drop if the test fails before the signal (no orphaned `karat`).
struct Karat(Option<Child>);

impl Drop for Karat {
    fn drop(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn wait_mark(w: &Work, k: &mut Karat) -> (u32, String) {
    let child = k.0.as_mut().unwrap();
    let start = Instant::now();
    loop {
        if let Some(m) = marks(&w.mark()).into_iter().next() {
            return m;
        }
        if let Some(status) = child.try_wait().unwrap() {
            let mut out = String::new();
            if let Some(mut o) = child.stdout.take() {
                let _ = std::io::Read::read_to_string(&mut o, &mut out);
            }
            panic!("karat finished before the fake child ran: {status}\n{out}");
        }
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "the fake child did not run"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `karat` with the fake `bin/` first in `PATH` and the working `TMPDIR`; signals are back to default if `env` supports
/// it.
fn karat(w: &Work, sites: &Path, apps: &Path, args: &[&str]) -> Karat {
    let bin = env!("CARGO_BIN_EXE_karat");
    let default_signal = Command::new("env")
        .args(["--default-signal=INT,TERM,HUP,QUIT", "true"])
        .status()
        .is_ok_and(|s| s.success());
    let mut cmd = if default_signal {
        let mut c = Command::new("env");
        c.args(["--default-signal=INT,TERM,HUP,QUIT", bin]);
        c
    } else {
        Command::new(bin)
    };
    let path = format!(
        "{}:{}",
        w.0.join("bin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    cmd.arg("--sites")
        .arg(sites)
        .arg("--apps")
        .arg(apps)
        .args(args)
        .env("PATH", path)
        .env("TMPDIR", w.0.join("tmp"))
        .env("RUST_LOG", "error")
        .env_remove("FRAPPE_BACKUP_ENCRYPTION_KEY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Karat(Some(cmd.spawn().unwrap()))
}

/// Sends a signal and waits until `karat` exits: (code, stdout, stderr).
fn signal_and_wait(mut k: Karat, sig: &str) -> (Option<i32>, String, String) {
    let mut child = k.0.take().unwrap();
    let st = Command::new("kill")
        .args([format!("-{sig}"), child.id().to_string()])
        .status()
        .unwrap();
    assert!(st.success());
    let start = Instant::now();
    loop {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        if start.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            panic!("karat did not exit after SIG{sig}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = child.wait_with_output().unwrap();
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The child is dead (the process is gone or a zombie).
fn gone(pid: u32) -> bool {
    let start = Instant::now();
    loop {
        match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            Err(_) => return true,
            Ok(s) => {
                let state = s.rsplit_once(") ").map(|(_, r)| r.chars().next());
                if matches!(state, Some(Some('Z' | 'X'))) {
                    return true;
                }
            }
        }
        if start.elapsed() > Duration::from_secs(10) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `gpg -c` with [`KEY`]: `plain` -> `dest` (encrypted), `plain` is deleted.
fn encrypt(plain: &Path, dest: &Path) {
    let mut c = Command::new("gpg")
        .args([
            "--batch",
            "--yes",
            "--passphrase-fd",
            "0",
            "--pinentry-mode",
            "loopback",
            "-c",
            "-o",
        ])
        .arg(dest)
        .arg(plain)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    c.stdin
        .take()
        .unwrap()
        .write_all(format!("{KEY}\n").as_bytes())
        .unwrap();
    assert!(c.wait().unwrap().success());
    std::fs::remove_file(plain).unwrap();
    assert!(karat_cli::restore::is_encrypted(dest).unwrap());
}

fn gz(path: &Path, text: &str) {
    let mut e = flate2::write::GzEncoder::new(
        std::fs::File::create(path).unwrap(),
        flate2::Compression::fast(),
    );
    e.write_all(text.as_bytes()).unwrap();
    e.finish().unwrap();
}

fn magic(path: &Path) -> [u8; 2] {
    let b = std::fs::read(path).unwrap();
    [b[0], b[1]]
}

/// The option file from the argv of the fake child: its mode, location, and content are checked; returns its directory.
fn check_defaults(w: &Work, args: &str, site_dir: &Path) -> PathBuf {
    let file = PathBuf::from(
        args.split(' ')
            .next()
            .and_then(|a| a.strip_prefix("--defaults-file="))
            .unwrap_or_else(|| panic!("--defaults-file is not the first argument: {args}")),
    );
    let dir = file.parent().unwrap().to_owned();
    assert_eq!(dir.parent(), Some(w.0.join("tmp").as_path()), "{file:?}");
    assert!(!file.starts_with(site_dir));
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&file), 0o600);
    assert!(!args.contains("pw'#x"), "password in argv: {args}");
    if have("my_print_defaults") {
        let out = Command::new("my_print_defaults")
            .arg(format!("--defaults-file={}", file.display()))
            .arg("client")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        if !text.contains("--password=*****") {
            assert!(
                text.lines()
                    .any(|l| l == format!("--password={DB_PASSWORD}")),
                "{text}"
            );
        }
    }
    dir
}

#[test]
fn encrypted_restore_signals() {
    if !have("gpg") {
        eprintln!("skipped: gpg not found");
        return;
    }
    for (sig, code) in [("INT", 1), ("TERM", 143), ("HUP", 129), ("QUIT", 131)] {
        let w = Work::new(&format!("restore-{sig}"));
        fake(&w, "mariadb");
        let sites = w.0.join("sites");
        let site_dir = sites.join("s.local");
        std::fs::create_dir_all(&site_dir).unwrap();
        std::fs::write(sites.join("common_site_config.json"), "{}").unwrap();
        // `db_password` = [`DB_PASSWORD`] in JSON.
        std::fs::write(
            site_dir.join("site_config.json"),
            r##"{"db_name": "kt_g3fixj_sig", "db_password": "kt\"#pw'#x"}"##,
        )
        .unwrap();
        let apps = w.0.join("apps");
        std::fs::create_dir_all(apps.join("frappe/frappe")).unwrap();
        std::fs::write(
            apps.join("frappe/frappe/__init__.py"),
            "__version__ = \"16.0.0\"\n",
        )
        .unwrap();
        let bk = w.0.join("bk");
        std::fs::create_dir_all(&bk).unwrap();
        let plain = bk.join("plain.sql.gz");
        gz(&plain, "-- MariaDB dump\n-- __Auth\nselect 1;\n");
        let f = bk.join("20261219_000000-s_local-database-enc.sql.gz");
        encrypt(&plain, &f);
        let gpg_path = PathBuf::from(format!("{}.gpg", f.display()));
        let stripped = bk.join("20261219_000000-s_local-database-enc.sql");

        let mut child = karat(
            &w,
            &sites,
            &apps,
            &[
                "--site",
                "s.local",
                "--force",
                "restore",
                f.to_str().unwrap(),
                "--encryption-key",
                KEY,
                "--db-root-password",
                "kt-root",
            ],
        );
        let (pid, args) = wait_mark(&w, &mut child);
        let opt_dir = check_defaults(&w, &args, &site_dir);
        assert!(args.contains("--user=kt_g3fixj_sig"), "{args}");
        assert_eq!(magic(&f), [0x1f, 0x8b], "plaintext during restore");
        assert!(karat_cli::restore::is_encrypted(&gpg_path).unwrap());

        let (got, stdout, stderr) = signal_and_wait(child, sig);
        assert_eq!(got, Some(code), "SIG{sig}\n{stdout}\n{stderr}");
        if sig == "INT" {
            assert!(stderr.ends_with("\nAborted!\n"), "{stderr:?}");
        }
        assert!(!stdout.contains("Command failed"), "{stdout}");
        assert!(gone(pid), "fake mariadb child still alive (SIG{sig})");
        assert!(
            karat_cli::restore::is_encrypted(&f).unwrap(),
            "original file put back (SIG{sig})"
        );
        assert!(!gpg_path.exists());
        assert!(!stripped.exists());
        assert!(!opt_dir.exists(), "options directory removed (SIG{sig})");
        assert_eq!(
            std::fs::read_dir(w.0.join("tmp")).unwrap().count(),
            0,
            "TMPDIR clean (SIG{sig})"
        );
    }
}

/// A copy of the sites from `KARAT_TEST_SITES` (config only) in the working directory.
fn copy_sites(w: &Work, src: &Path) -> (PathBuf, String) {
    let common = std::fs::read_to_string(src.join("common_site_config.json")).unwrap();
    let v = karat_core::json::orjson_loads(&common).unwrap();
    let site = v
        .get("default_site")
        .and_then(|s| s.as_str())
        .unwrap_or("karat.localhost")
        .to_owned();
    let sites = w.0.join("sites");
    std::fs::create_dir_all(sites.join(&site)).unwrap();
    std::fs::write(sites.join("common_site_config.json"), common).unwrap();
    std::fs::copy(
        src.join(&site).join("site_config.json"),
        sites.join(&site).join("site_config.json"),
    )
    .unwrap();
    (sites, site)
}

#[test]
fn backup_and_partial_restore_signals() {
    let Ok(src) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("skipped: KARAT_TEST_SITES is not set");
        return;
    };
    let apps = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var/apps");
    if !have("gpg") || !apps.join("frappe").is_dir() {
        eprintln!("skipped: gpg or var/apps not found");
        return;
    }
    let src = PathBuf::from(src);

    // backup + SIGTERM while `mariadb-dump` runs.
    let w = Work::new("backup");
    fake(&w, "mariadb-dump");
    fake(&w, "mysqldump");
    let (sites, site) = copy_sites(&w, &src);
    let bk = w.0.join("bk");
    let child = {
        let mut c = karat(
            &w,
            &sites,
            &apps,
            &[
                "--site",
                &site,
                "backup",
                "--backup-path",
                bk.to_str().unwrap(),
            ],
        );
        let (pid, args) = wait_mark(&w, &mut c);
        let file = PathBuf::from(
            args.split(' ')
                .next()
                .and_then(|a| a.strip_prefix("--defaults-file="))
                .unwrap(),
        );
        let dir = file.parent().unwrap().to_owned();
        assert_eq!(dir.parent(), Some(w.0.join("tmp").as_path()));
        assert!(args.contains("--single-transaction"), "{args}");
        (c, pid, dir)
    };
    let (c, pid, dir) = child;
    let (got, stdout, stderr) = signal_and_wait(c, "TERM");
    assert_eq!(got, Some(143), "{stdout}\n{stderr}");
    assert!(gone(pid), "fake mariadb-dump still alive");
    assert!(!dir.exists(), "options directory removed");
    let left: Vec<String> = std::fs::read_dir(&bk)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        left.iter().any(|n| n.ends_with("-database.sql.gz")),
        "the partial dump file stays, as upstream: {left:?}"
    );
    drop(w);

    // Encrypted partial-restore + SIGHUP during the import.
    let w = Work::new("partial");
    fake(&w, "mariadb");
    fake(&w, "mysql");
    let (sites, site) = copy_sites(&w, &src);
    let bk = w.0.join("bk");
    std::fs::create_dir_all(&bk).unwrap();
    let plain = bk.join("plain.sql.gz");
    gz(
        &plain,
        "-- MariaDB dump\n-- Partial Backup of Frappe Site\n-- Backup contains: tabToDo\nselect 1;\n",
    );
    let f = bk.join("20261219_000000-partial-database-enc.sql.gz");
    encrypt(&plain, &f);
    let gpg_path = PathBuf::from(format!("{}.gpg", f.display()));
    let mut c = karat(
        &w,
        &sites,
        &apps,
        &[
            "--site",
            &site,
            "partial-restore",
            f.to_str().unwrap(),
            "--encryption-key",
            KEY,
        ],
    );
    let (pid, args) = wait_mark(&w, &mut c);
    let dir = PathBuf::from(
        args.split(' ')
            .next()
            .and_then(|a| a.strip_prefix("--defaults-file="))
            .unwrap(),
    )
    .parent()
    .unwrap()
    .to_owned();
    assert!(args.contains("--safe-updates"), "import step: {args}");
    assert_eq!(magic(&f), [0x1f, 0x8b]);
    let (got, stdout, stderr) = signal_and_wait(c, "HUP");
    assert_eq!(got, Some(129), "{stdout}\n{stderr}");
    assert!(gone(pid), "fake mariadb still alive");
    assert!(karat_cli::restore::is_encrypted(&f).unwrap());
    assert!(!gpg_path.exists());
    assert!(!dir.exists());
}
