//! G4C-4 (K-M5-76, lajur G4-fix-j): prompt sandi CLI tanpa terminal pengendali jatuh ke stdin seperti
//! `getpass.unix_getpass` Python (`/dev/tty` gagal, stdin bukan terminal -> `fallback_getpass`: `GetPassWarning`,
//! "Warning: Password input may be echoed.", prompt ke stderr, satu baris stdin; stdin habis -> `EOFError`), dipakai
//! upstream `frappe/commands/site.py:set_user_password` dan `frappe/database/mariadb/setup_db.py:get_root_connection`.
//! Sebelum G4-fix-j Karat (`rpassword::prompt_password`) gagal dengan "/dev/tty: No such device or address".
//!
//! Biner `karat` dijalankan di sesi baru tanpa terminal pengendali (`setsid -w`), tanpa DB: `set-admin-password`
//! dengan stdin kosong berhenti di `EOFError` sebelum koneksi DB; `drop-site --no-backup` dengan sandi root lewat pipa
//! membaca sandi lalu gagal menyambung ke port tertutup (klien `mariadb`, tanpa tulisan apa pun).
//!
//! ```sh
//! cargo test -p karat-cli --test g4fixj_getpass
//! ```
//!
//! Dilewati bila `setsid` tidak ada.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Direktori kerja sementara di bawah `target/` (bukan disk root), dihapus saat drop.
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

/// `setsid -w karat --sites <sites> [--apps var/apps] <args>` dengan `stdin` disalurkan lewat pipa.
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
fn prompt_sandi_jatuh_ke_stdin() {
    if !have("setsid") {
        eprintln!("dilewati: setsid tidak ada");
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
    // Port 9 tertutup: koneksi apa pun gagal seketika, tidak ada DB yang tersentuh.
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

    // stdin habis: EOFError (exit 1) sesudah prompt, sebelum DB.
    let o = karat_setsid(&sites, &["--site", site, "set-admin-password"], "");
    warned(&o, "Administrator's password for g4fixj.localhost: ");
    assert_eq!(o.code, 1, "{}", o.stderr);
    assert!(o.stderr.contains("EOFError"), "{}", o.stderr);

    // Sandi root lewat pipa dibaca, lalu klien `mariadb` gagal menyambung (bukan galat `/dev/tty`).
    if have("mariadb") || have("mysql") {
        let o = karat_setsid(&sites, &["drop-site", site, "--no-backup"], "rahasia\n");
        warned(&o, "MySQL root password: ");
        assert_ne!(o.code, 0, "{}", o.stderr);
        assert!(sites.join(site).join("site_config.json").is_file());
    }
}
