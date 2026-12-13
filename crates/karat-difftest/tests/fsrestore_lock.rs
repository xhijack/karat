//! Kunci oracle `scripts/harness.sh` (M4-D21 a, docs/m4/plan.md tahap S2): uji dua proses. Kunci eksklusif jendela
//! (`oracle_window_begin`) menahan kunci bersama (`oracle_lock_shared`) dan sebaliknya; dua kunci bersama boleh
//! serentak; perintah yang membawa token jendela tidak menunggu jendelanya sendiri.
//!
//! Sejak M5 (docs/m5/plan.md M5-D5 k, M5-D18 h butir 1): penanda kotor `<kunci>.dirty` yang ditulis
//! `oracle_window_begin` dan hanya dihapus `oracle_dirty_clear` menolak kunci bersama walau penahan jendela sudah mati,
//! dan `restore_oracle`/`reset_oracle_files`/`flush_oracle_cache` di luar jendela gagal `TIDAK-DIJALANKAN` tanpa
//! memanggil `docker`.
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

    fn dirty(&self) -> PathBuf {
        let mut p = self.lock.as_os_str().to_owned();
        p.push(".dirty");
        PathBuf::from(p)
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

    // M5-D5 k: penanda kotor ditulis saat jendela dibuka; menghapusnya butuh token jendela.
    let dirty = env.dirty();
    let text = std::fs::read_to_string(&dirty).unwrap();
    assert!(text.contains("label=uji-excl\n"), "{text}");
    assert!(text.contains(&format!("token={token}\n")), "{text}");
    let clear = env.run("oracle_dirty_clear");
    assert_eq!(clear.status.code(), Some(1));
    assert!(
        stderr(&clear).contains("TIDAK-DIJALANKAN"),
        "{}",
        stderr(&clear)
    );
    assert!(dirty.exists());

    // Token salah tidak boleh menutup jendela.
    let wrong = env
        .cmd("oracle_window_end")
        .env("KARAT_ORACLE_WINDOW", "w-palsu")
        .output()
        .unwrap();
    assert_eq!(wrong.status.code(), Some(1));
    assert_eq!(env.token(), token);

    // Langkah akhir jendela lulus: penanda dihapus, lalu tutup; kunci bersama langsung tersedia.
    let close = env
        .cmd("oracle_dirty_clear && oracle_window_end")
        .env("KARAT_ORACLE_WINDOW", &token)
        .output()
        .unwrap();
    assert!(close.status.success(), "{}", stderr(&close));
    assert!(!stderr(&close).contains("PERINGATAN"), "{}", stderr(&close));
    assert!(!dirty.exists());
    assert_eq!(env.token(), "");
    let after = env.run("ORACLE_LOCK_WAIT=0 oracle_lock_shared && ! inside_oracle_window");
    assert!(after.status.success(), "{}", stderr(&after));
}

/// M5-D5 k: jendela yang ditutup tanpa `oracle_dirty_clear` meninggalkan penanda; kunci bersama (dengan atau tanpa
/// tunggu) ditolak sampai jendela berikutnya menyelesaikan pemulihan.
#[test]
fn penanda_kotor_menolak_kunci_bersama() {
    let env = Env::new("dirty");
    let open = env.run("oracle_window_begin uji-dirty");
    assert!(open.status.success(), "{}", stderr(&open));
    let token = env.token();
    let close = env
        .cmd("oracle_window_end")
        .env("KARAT_ORACLE_WINDOW", &token)
        .output()
        .unwrap();
    assert!(close.status.success(), "{}", stderr(&close));
    assert!(
        stderr(&close).contains("PERINGATAN: jendela ditutup dengan penanda kotor"),
        "{}",
        stderr(&close)
    );
    assert!(env.dirty().exists());
    for wait in ["0", "2"] {
        let t0 = Instant::now();
        let o = env.run(&format!("ORACLE_LOCK_WAIT={wait} oracle_lock_shared"));
        assert_eq!(o.status.code(), Some(1), "wait {wait}: {}", stderr(&o));
        assert!(stderr(&o).contains("oracle kotor"), "{}", stderr(&o));
        assert!(stderr(&o).contains("'uji-dirty'"), "{}", stderr(&o));
        assert!(
            t0.elapsed() < Duration::from_secs(2),
            "penanda kotor harus gagal tanpa menunggu"
        );
    }
    // Kunci bersama yang ditolak tidak tertinggal: jendela berikutnya langsung terbuka dan mencatat penanda lama.
    let open = env.run("ORACLE_WINDOW_WAIT=1 oracle_window_begin uji-pulih");
    assert!(open.status.success(), "{}", stderr(&open));
    assert!(
        stderr(&open).contains("masih ada; mulai dari langkah pemulihan"),
        "{}",
        stderr(&open)
    );
    let text = std::fs::read_to_string(env.dirty()).unwrap();
    assert!(text.contains("label=uji-pulih\n"), "{text}");
    assert!(text.contains("prev=uji-dirty\n"), "{text}");
    let token = env.token();
    let done = env
        .cmd("oracle_dirty_clear && oracle_window_end")
        .env("KARAT_ORACLE_WINDOW", &token)
        .output()
        .unwrap();
    assert!(done.status.success(), "{}", stderr(&done));
    assert!(!env.dirty().exists());
    let after = env.run("ORACLE_LOCK_WAIT=0 oracle_lock_shared");
    assert!(after.status.success(), "{}", stderr(&after));
}

/// M5-D18 h butir 1: tanpa token jendela, pemulihan, reset berkas, dan FLUSHALL oracle gagal `TIDAK-DIJALANKAN`
/// sebelum `docker` dipanggil (program `docker` tiruan di PATH mencatat setiap panggilan).
#[test]
fn pagar_oracle_hidup_tanpa_token() {
    let env = Env::new("pagar");
    let bin = env.dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let calls = env.dir.join("docker-calls");
    let docker = bin.join("docker");
    std::fs::write(
        &docker,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >>'{}'\nexit 0\n",
            calls.display()
        ),
    )
    .unwrap();
    assert!(
        Command::new("chmod")
            .arg("+x")
            .arg(&docker)
            .status()
            .unwrap()
            .success()
    );
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    for f in ["restore_oracle", "reset_oracle_files", "flush_oracle_cache"] {
        // Token palsu dan tanpa token: sama-sama ditolak.
        for token in [None, Some("w-palsu")] {
            let mut c = env.cmd(&format!("{f}; echo rc=$?"));
            c.env("PATH", &path);
            if let Some(t) = token {
                c.env("KARAT_ORACLE_WINDOW", t);
            }
            let o = c.output().unwrap();
            let out = String::from_utf8_lossy(&o.stdout).into_owned();
            assert!(out.contains("rc=1"), "{f} {token:?}: {out} {}", stderr(&o));
            assert!(
                stderr(&o).contains("TIDAK-DIJALANKAN"),
                "{f}: {}",
                stderr(&o)
            );
        }
    }
    assert!(
        !calls.exists(),
        "docker terpanggil tanpa jendela: {}",
        std::fs::read_to_string(&calls).unwrap_or_default()
    );
    // Di dalam jendela sendiri pagar terbuka: flush_oracle_cache sampai ke docker (tiruan).
    let open = env.run("oracle_window_begin uji-pagar");
    assert!(open.status.success(), "{}", stderr(&open));
    let token = env.token();
    let o = env
        .cmd("flush_oracle_cache && oracle_dirty_clear && oracle_window_end")
        .env("PATH", &path)
        .env("KARAT_ORACLE_WINDOW", &token)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    let log = std::fs::read_to_string(&calls).unwrap();
    assert!(
        log.contains("exec -T redis-cache redis-cli FLUSHALL"),
        "{log}"
    );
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
        .cmd("oracle_dirty_clear && oracle_window_end")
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
    // Kunci eksklusif lepas, tetapi penanda kotor tetap (M5-D5 k): kunci bersama ditolak, bukan "tersedia lagi".
    let o = env.run("ORACLE_LOCK_WAIT=0 oracle_lock_shared");
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert!(stderr(&o).contains("oracle kotor"), "{}", stderr(&o));
    assert!(env.dirty().exists());
}
