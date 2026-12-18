//! Uji integrasi G3E-3 dan G3E-1 (K-M5-53; review-g3 butir E3, E6) lewat biner `karat` dengan biner client palsu di
//! `PATH` (`mariadb`/`mariadb-dump` yang mencatat argv lalu `exec sleep`), jadi child yang harus dimatikan nyata.
//!
//! - `restore_terenkripsi_sinyal` (tanpa DB; butuh `gpg`): `karat restore <f>-enc.sql.gz --force` dengan password DB
//!   `kt"#pw'#x`; selama child `mariadb` pertama (`_is_scheduler_enabled`) berjalan, plaintext ada di `<f>` dan aslinya
//!   di `<f>.gpg`, berkas opsi `<TMPDIR>/karat-my-<acak>/my.cnf` (direktori 0700, berkas 0600, di luar direktori site)
//!   memuat password ter-escape yang dibaca `my_print_defaults` utuh (bila ada). Lalu SIGINT/SIGTERM/SIGHUP ke `karat`:
//!   exit 1 + `\nAborted!` di stderr (click) / 143 / 129, child mati, `<f>` kembali terenkripsi (8c0d), tanpa `<f>.gpg`
//!   dan plaintext, direktori opsi terhapus.
//! - `backup_dan_partial_restore_sinyal` (butuh `KARAT_TEST_SITES` dan `gpg`): `karat backup` dengan `mariadb-dump`
//!   palsu + SIGTERM (child mati, berkas opsi terhapus, berkas backup parsial tetap seperti upstream), dan
//!   `partial-restore` terenkripsi dengan `mariadb` palsu di langkah impor + SIGHUP (berkas `.gpg` dikembalikan).
//!
//! Sinyal dikirim dengan biner `kill`; `karat` dijalankan lewat `env --default-signal=INT,TERM,HUP` bila tersedia,
//! karena shell latar mewariskan SIGINT yang diabaikan (dan `karat` menghormatinya seperti Python).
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

/// Direktori kerja; dihapus saat drop beserta child palsu yang tersisa.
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

/// Biner palsu: catat `<pid> <argv>` lalu menjadi `sleep 120` (pid sama).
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

/// Proses `karat` yang dimatikan saat drop bila uji gagal sebelum sinyal (tidak ada `karat` yatim).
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
            panic!("karat selesai sebelum child palsu jalan: {status}\n{out}");
        }
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "child palsu tidak jalan"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `karat` dengan `PATH` diawali `bin/` palsu dan `TMPDIR` kerja; sinyal kembali bawaan bila `env` mendukungnya.
fn karat(w: &Work, sites: &Path, apps: &Path, args: &[&str]) -> Karat {
    let bin = env!("CARGO_BIN_EXE_karat");
    let default_signal = Command::new("env")
        .args(["--default-signal=INT,TERM,HUP", "true"])
        .status()
        .is_ok_and(|s| s.success());
    let mut cmd = if default_signal {
        let mut c = Command::new("env");
        c.args(["--default-signal=INT,TERM,HUP", bin]);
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

/// Kirim sinyal lalu tunggu `karat` keluar: (kode, stdout, stderr).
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
            panic!("karat tidak keluar sesudah SIG{sig}");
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

/// Child sudah mati (proses hilang atau zombie).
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

/// `gpg -c` dengan [`KEY`]: `plain` -> `dest` (terenkripsi), `plain` dihapus.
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

/// Berkas opsi dari argv child palsu: diperiksa mode, lokasi, dan isinya; dikembalikan direktorinya.
fn check_defaults(w: &Work, args: &str, site_dir: &Path) -> PathBuf {
    let file = PathBuf::from(
        args.split(' ')
            .next()
            .and_then(|a| a.strip_prefix("--defaults-file="))
            .unwrap_or_else(|| panic!("--defaults-file bukan argumen pertama: {args}")),
    );
    let dir = file.parent().unwrap().to_owned();
    assert_eq!(dir.parent(), Some(w.0.join("tmp").as_path()), "{file:?}");
    assert!(!file.starts_with(site_dir));
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&file), 0o600);
    assert!(!args.contains("pw'#x"), "password di argv: {args}");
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
fn restore_terenkripsi_sinyal() {
    if !have("gpg") {
        eprintln!("dilewati: gpg tidak ada");
        return;
    }
    for (sig, code) in [("INT", 1), ("TERM", 143), ("HUP", 129)] {
        let w = Work::new(&format!("restore-{sig}"));
        fake(&w, "mariadb");
        let sites = w.0.join("sites");
        let site_dir = sites.join("s.local");
        std::fs::create_dir_all(&site_dir).unwrap();
        std::fs::write(sites.join("common_site_config.json"), "{}").unwrap();
        // `db_password` = [`DB_PASSWORD`] dalam JSON.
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
        assert_eq!(magic(&f), [0x1f, 0x8b], "plaintext selama restore");
        assert!(karat_cli::restore::is_encrypted(&gpg_path).unwrap());

        let (got, stdout, stderr) = signal_and_wait(child, sig);
        assert_eq!(got, Some(code), "SIG{sig}\n{stdout}\n{stderr}");
        if sig == "INT" {
            assert!(stderr.ends_with("\nAborted!\n"), "{stderr:?}");
        }
        assert!(!stdout.contains("Command failed"), "{stdout}");
        assert!(gone(pid), "child mariadb palsu masih hidup (SIG{sig})");
        assert!(
            karat_cli::restore::is_encrypted(&f).unwrap(),
            "berkas asli dikembalikan (SIG{sig})"
        );
        assert!(!gpg_path.exists());
        assert!(!stripped.exists());
        assert!(!opt_dir.exists(), "direktori opsi terhapus (SIG{sig})");
        assert_eq!(
            std::fs::read_dir(w.0.join("tmp")).unwrap().count(),
            0,
            "TMPDIR bersih (SIG{sig})"
        );
    }
}

/// Salinan sites dari `KARAT_TEST_SITES` (config saja) di direktori kerja.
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
fn backup_dan_partial_restore_sinyal() {
    let Ok(src) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("dilewati: KARAT_TEST_SITES tidak diset");
        return;
    };
    let apps = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var/apps");
    if !have("gpg") || !apps.join("frappe").is_dir() {
        eprintln!("dilewati: gpg atau var/apps tidak ada");
        return;
    }
    let src = PathBuf::from(src);

    // backup + SIGTERM saat `mariadb-dump` berjalan.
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
    assert!(gone(pid), "mariadb-dump palsu masih hidup");
    assert!(!dir.exists(), "direktori opsi terhapus");
    let left: Vec<String> = std::fs::read_dir(&bk)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        left.iter().any(|n| n.ends_with("-database.sql.gz")),
        "berkas dump parsial tetap seperti upstream: {left:?}"
    );
    drop(w);

    // partial-restore terenkripsi + SIGHUP saat impor.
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
    assert!(args.contains("--safe-updates"), "langkah impor: {args}");
    assert_eq!(magic(&f), [0x1f, 0x8b]);
    let (got, stdout, stderr) = signal_and_wait(c, "HUP");
    assert_eq!(got, Some(129), "{stdout}\n{stderr}");
    assert!(gone(pid), "mariadb palsu masih hidup");
    assert!(karat_cli::restore::is_encrypted(&f).unwrap());
    assert!(!gpg_path.exists());
    assert!(!dir.exists());
}
