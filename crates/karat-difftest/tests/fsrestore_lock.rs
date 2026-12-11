//! Kunci oracle `scripts/harness.sh` (M4-D21 a, docs/m4/plan.md tahap S2): uji dua proses. Kunci eksklusif jendela
//! (`oracle_window_begin`) menahan kunci bersama (`oracle_lock_shared`) dan sebaliknya; dua kunci bersama boleh
//! serentak; perintah yang membawa token jendela tidak menunggu jendelanya sendiri.
//!
//! Memakai file kunci sementara (`KARAT_ORACLE_LOCK`), bukan `/tmp/karat-oracle.lock`, jadi aman dijalankan saat agen
//! lain memegang kunci oracle sungguhan. Butuh `bash`, `flock`, dan `setsid` (util-linux).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct Env {
    dir: PathBuf,
    lock: PathBuf,
}

impl Env {
    fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "karat-oracle-lock-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let lock = dir.join("oracle.lock");
        Env { dir, lock }
    }

    fn cmd(&self, script: &str) -> Command {
        let mut c = Command::new("bash");
        c.arg("-c")
            .arg(format!("set -u; source scripts/harness.sh; {script}"))
            .current_dir(repo_root())
            .env("KARAT_ORACLE_LOCK", &self.lock)
            .env_remove("KARAT_ORACLE_WINDOW")
            .env_remove("ORACLE_LOCK_WAIT")
            .env_remove("ORACLE_WINDOW_WAIT");
        c
    }

    fn run(&self, script: &str) -> Output {
        self.cmd(script).output().unwrap()
    }

    /// Proses latar yang memegang kunci bersama sampai file `release` dihapus; menunggu sampai kunci didapat.
    fn hold_shared(&self, name: &str) -> (Child, PathBuf) {
        let ready = self.dir.join(format!("{name}.ready"));
        let hold = self.dir.join(format!("{name}.hold"));
        std::fs::write(&hold, "").unwrap();
        let child = self
            .cmd(&format!(
                "ORACLE_LOCK_WAIT=0 oracle_lock_shared || exit 7; : > '{}'; \
                 while [ -e '{}' ]; do sleep 0.05; done",
                ready.display(),
                hold.display()
            ))
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        wait_for(|| ready.exists(), "pemegang kunci bersama siap");
        (child, hold)
    }

    fn token(&self) -> String {
        let out = self.run("oracle_window_token");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        // Tutup jendela yang tersisa (penahan setsid) sebelum direktori dihapus.
        let t = self.token();
        if !t.is_empty() {
            let _ = self
                .cmd("oracle_window_end")
                .env("KARAT_ORACLE_WINDOW", &t)
                .output();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn wait_for(mut f: impl FnMut() -> bool, what: &str) {
    let start = Instant::now();
    while !f() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "tidak terjadi: {what}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn jendela_menahan_kunci_bersama() {
    let env = Env::new("excl");
    // Proses 1 membuka jendela; penahannya hidup setelah shell pembuka keluar.
    let open = env.run("oracle_window_begin uji-excl");
    assert!(open.status.success(), "{}", stderr(&open));
    let token = env.token();
    assert!(token.starts_with('w'), "token: {token:?}");
    assert_eq!(
        String::from_utf8(open.stdout).unwrap().trim(),
        format!("export KARAT_ORACLE_WINDOW={token}")
    );

    // Proses 2 tanpa token: gagal cepat, atau gagal sesudah batas tunggu.
    let fast = env.run("ORACLE_LOCK_WAIT=0 oracle_lock_shared");
    assert_eq!(fast.status.code(), Some(1));
    assert!(
        stderr(&fast).contains("jendela oracle aktif"),
        "{}",
        stderr(&fast)
    );
    assert!(stderr(&fast).contains("uji-excl"), "{}", stderr(&fast));
    let t0 = Instant::now();
    let slow = env.run("ORACLE_LOCK_WAIT=1 oracle_lock_shared");
    assert_eq!(slow.status.code(), Some(1));
    assert!(t0.elapsed() >= Duration::from_millis(900));
    assert!(
        stderr(&slow).contains("tidak didapat dalam 1 detik"),
        "{}",
        stderr(&slow)
    );

    // Proses 3 dengan token jendela: tidak menunggu dirinya sendiri; jendela kedua di dalamnya no-op.
    let inside = env
        .cmd("ORACLE_LOCK_WAIT=0 oracle_lock_shared && oracle_window_begin lagi && inside_oracle_window")
        .env("KARAT_ORACLE_WINDOW", &token)
        .output()
        .unwrap();
    assert!(inside.status.success(), "{}", stderr(&inside));
    assert!(stderr(&inside).contains("kunci bersama oracle tidak diambil"));

    // Token salah tidak boleh menutup jendela.
    let wrong = env
        .cmd("oracle_window_end")
        .env("KARAT_ORACLE_WINDOW", "w-palsu")
        .output()
        .unwrap();
    assert_eq!(wrong.status.code(), Some(1));
    assert_eq!(env.token(), token);

    // Tutup; kunci bersama langsung tersedia.
    let close = env
        .cmd("oracle_window_end")
        .env("KARAT_ORACLE_WINDOW", &token)
        .output()
        .unwrap();
    assert!(close.status.success(), "{}", stderr(&close));
    assert_eq!(env.token(), "");
    let after = env.run("ORACLE_LOCK_WAIT=0 oracle_lock_shared && ! inside_oracle_window");
    assert!(after.status.success(), "{}", stderr(&after));
}

#[test]
fn kunci_bersama_menahan_jendela() {
    let env = Env::new("shared");
    // Dua pemegang bersama serentak.
    let (mut a, hold_a) = env.hold_shared("a");
    let (mut b, hold_b) = env.hold_shared("b");

    // Jendela menunggu semua kunci bersama lepas; dengan batas 1 detik gagal.
    let t0 = Instant::now();
    let fail = env.run("ORACLE_WINDOW_WAIT=1 oracle_window_begin uji-shared");
    assert_eq!(fail.status.code(), Some(1), "{}", stderr(&fail));
    assert!(t0.elapsed() >= Duration::from_millis(900));
    assert!(
        stderr(&fail).contains("masih dipegang"),
        "{}",
        stderr(&fail)
    );
    assert_eq!(env.token(), "");

    // Satu pemegang lepas: masih tertahan pemegang kedua.
    std::fs::remove_file(&hold_a).unwrap();
    assert!(a.wait().unwrap().success());
    let fail = env.run("ORACLE_WINDOW_WAIT=1 oracle_window_begin uji-shared");
    assert_eq!(fail.status.code(), Some(1));

    // Jendela yang sedang menunggu mendapat kunci begitu pemegang terakhir lepas.
    let waiting = env
        .cmd("ORACLE_WINDOW_WAIT=20 oracle_window_begin uji-shared")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        env.token(),
        "",
        "jendela tidak boleh terbuka selama kunci bersama dipegang"
    );
    std::fs::remove_file(&hold_b).unwrap();
    assert!(b.wait().unwrap().success());
    let out = waiting.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let token = env.token();
    assert!(!token.is_empty());

    // Selama jendela terbuka, kunci bersama baru ditolak.
    let fast = env.run("ORACLE_LOCK_WAIT=0 oracle_lock_shared");
    assert_eq!(fast.status.code(), Some(1));
    let close = env
        .cmd("oracle_window_end")
        .env("KARAT_ORACLE_WINDOW", &token)
        .output()
        .unwrap();
    assert!(close.status.success(), "{}", stderr(&close));
}

#[test]
fn penahan_jendela_berumur_terbatas() {
    let env = Env::new("max");
    let open = env.run("ORACLE_WINDOW_MAX=1 oracle_window_begin uji-max");
    assert!(open.status.success(), "{}", stderr(&open));
    // Penahan keluar sendiri sesudah umur maksimum (penjaga bila agen gerbang mati tanpa oracle_window_end).
    wait_for(|| env.token().is_empty(), "penahan jendela keluar sendiri");
    wait_for(
        || {
            env.run("ORACLE_LOCK_WAIT=0 oracle_lock_shared")
                .status
                .success()
        },
        "kunci bersama tersedia lagi",
    );
}
