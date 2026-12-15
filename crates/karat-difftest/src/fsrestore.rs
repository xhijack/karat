//! Pemulihan berkas site (H3, docs/m4/plan.md tahap S2, M4-D1) dan aturan kunci oracle untuk pemanggil Rust
//! (M4-D21 a).
//!
//! Snapshot berkas `fixtures/files.tar` dibuat `FORCE=1 scripts/snapshot.sh` dari `sites/oracle.localhost` di jendela
//! fixture (tar deterministik, anggota `public/files/…` dan `private/files/…`, tanpa `.temp-*`) dan berpasangan dengan
//! `fixtures/snapshot.sql.gz`: baris `tabFile` snapshot merujuk berkas di dalamnya. [`reset_files`] mengosongkan
//! `public/files` dan `private/files` satu site lalu mengekstrak tar itu, sama dengan `scripts/harness.sh:
//! reset_oracle_files` dan `reset_karat_files`. Tanpa ini berkas sisa skenario membuat
//! `frappe/core/doctype/file/utils.py:generate_file_name` memberi akhiran hash (`path_exists` atas
//! `frappe/utils/__init__.py:get_files_path`), sehingga `file_url` berbeda antar-run dan antar-sisi
//! (docs/m4/files.md 5.5).
//!
//! Sisi oracle hanya boleh dipulihkan di jendela pemulihan (M4-D4 a/d): perintahnya
//! `docker compose -p <proyek> exec -T -u frappe backend sh -c …` dengan tar lewat stdin. Sisi Karat memakai `tar`
//! lokal. Keduanya menolak direktori yang tidak memuat `site_config.json`, dan setiap anggota tar diperiksa lebih
//! dulu (hanya berkas biasa dan direktori di bawah `public/files` atau `private/files`, tanpa `..`).
//!
//! [`manifest`] memberi daftar `sha256sum` berkas kedua direktori (format `fixtures/files-v4.sha256`, urut path,
//! `.temp-*` diabaikan karena `frappe/handler.py:upload_file` menulis lalu menghapusnya, docs/m4/acceptance.md jebakan
//! 3).
//!
//! **Pagar oracle hidup** (docs/m5/plan.md M5-D18 h butir 1, M5-D5 l): tulisan harness ke oracle hidup (reset DB
//! `reset-db`, `FLUSHALL` cache, reset berkas) hanya di dalam jendela pemulihan sendiri ([`inside_oracle_window`]);
//! di luar jendela [`guard_live_oracle`] menolak dengan pesan `TIDAK-DIJALANKAN` sebelum perintah apa pun dijalankan.
//! Sasaran dianggap oracle hidup bila proyek compose = [`LIVE_ORACLE_PROJECT`] atau nama DB tidak berawalan `karat_`
//! (DB site oracle dibuat `bench new-site` dengan nama acak `_<hex>`; DB Karat, pristine, dan OE selalu `karat_…`,
//! M5-D6). **Penanda kotor** (M5-D5 k): [`oracle_dirty_path`] (`<kunci>.dirty`) ditulis `oracle_window_begin` dan
//! dihapus `oracle_dirty_clear` di langkah akhir jendela; selama ada, kunci bersama ditolak
//! (`crate::guard::acquire_shared`).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Direktori `sites` bench di container `backend` oracle.
pub const ORACLE_SITES_DIR: &str = "/home/frappe/frappe-bench/sites";

/// File kunci oracle bawaan (`scripts/harness.sh: ORACLE_LOCK`); `KARAT_ORACLE_LOCK` menimpanya (uji).
pub const ORACLE_LOCK_DEFAULT: &str = "/tmp/karat-oracle.lock";

/// Batas waktu satu perintah pemulihan (docker atau tar lokal).
pub const FS_TIMEOUT: Duration = Duration::from_secs(120);

/// Direktori berkas site yang dipulihkan (`get_files_path` publik dan privat).
pub const FILE_DIRS: [&str; 2] = ["public/files", "private/files"];

/// Sisi yang berkasnya dipulihkan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsSide {
    /// Filesystem lokal (Karat, `var/sites-…/<site>`).
    Local,
    /// Container `backend` proyek compose oracle (bawaan `karat-oracle`); path site di dalam container
    /// (`ORACLE_SITES_DIR/<site>`). Hanya di jendela pemulihan.
    OracleCompose { project: String },
}

/// Hasil [`reset_files`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsReset {
    /// Jumlah berkas biasa di `public/files` + `private/files` sesudah pemulihan.
    pub files: usize,
    /// Anggota tar yang diekstrak (0 bila tanpa tar).
    pub members: usize,
}

/// Skrip pemulihan satu site, dijalankan `sh -c SKRIP sh <direktori site> <0|1 ada tar>` di sisi mana pun.
/// `find -mindepth 1 -delete` juga menghapus berkas titik (`.temp-*`). Keluaran: jumlah berkas biasa sesudahnya.
const RESET_SCRIPT: &str = r#"set -eu
cd "$1"
[ -f site_config.json ] || { echo "bukan direktori site (tanpa site_config.json): $1" >&2; exit 3; }
for d in public/files private/files; do
  mkdir -p "$d"
  find "$d" -mindepth 1 -delete
done
if [ "$2" = 1 ]; then
  tar -xf - --no-same-owner
fi
find public/files private/files -type d -user "$(id -u)" -exec chmod a+rwx {} +
find public/files private/files -type f | wc -l"#;

/// Skrip manifest: `sha256sum` setiap berkas biasa (tanpa `.temp-*`), path relatif direktori site, urut `LC_ALL=C`.
const MANIFEST_SCRIPT: &str = r#"set -eu
cd "$1"
[ -f site_config.json ] || { echo "bukan direktori site (tanpa site_config.json): $1" >&2; exit 3; }
find public/files private/files -type f ! -name '.temp-*' -print0 2>/dev/null | LC_ALL=C sort -z \
  | xargs -0 -r sha256sum"#;

/// Kosongkan `public/files` dan `private/files` di `site_dir` (direktori site, `<sites>/<site>`) lalu ekstrak `tar`
/// (bila ada). `tar = None` hanya mengosongkan (snapshot tanpa berkas, mis. fixture v3). Sesudahnya direktori berkas
/// milik pemroses dibuka `a+rwx` (tar membawa mode 755): di OE (M5-D18) direktori kerja milik host, sedangkan
/// gunicorn container berjalan sebagai uid `frappe` dan `frappe/handler.py:upload_file` menulis
/// `public/files/.temp-*` di sana (M5 S9, `write/file/settings_reset`). Direktori milik uid lain dilewati.
///
/// Dipanggil runner untuk `isolation: reset` (`runner.rs: reset_side`, tahap S3) sesudah `dbdiff::reset_db`, dengan
/// `site_dir` = `--karat-sites/<karat-host>` untuk sisi Karat dan `ORACLE_SITES_DIR/<oracle-host>` untuk oracle.
///
/// Sisi oracle hidup ([`LIVE_ORACLE_PROJECT`]) di luar jendela sendiri ditolak `TIDAK-DIJALANKAN` sebelum `docker`
/// dipanggil (M5-D18 h butir 1).
pub fn reset_files(side: &FsSide, site_dir: &Path, tar: Option<&Path>) -> Result<FsReset, String> {
    reset_files_with("docker", side, site_dir, tar, inside_oracle_window())
}

/// Seperti [`reset_files`] dengan program `docker` dan keadaan jendela yang bisa diganti (uji).
fn reset_files_with(
    docker: &str,
    side: &FsSide,
    site_dir: &Path,
    tar: Option<&Path>,
    inside_window: bool,
) -> Result<FsReset, String> {
    if let FsSide::OracleCompose { project } = side {
        live_oracle_guard(
            &LiveOracleTarget::Compose(project),
            "reset berkas oracle",
            inside_window,
        )?;
    }
    let members = match tar {
        Some(t) => check_tar(t)?,
        None => 0,
    };
    let has_tar = if tar.is_some() { "1" } else { "0" };
    let out = run_script(docker, side, site_dir, RESET_SCRIPT, &[has_tar], tar)?;
    let files = out
        .trim()
        .parse::<usize>()
        .map_err(|_| format!("keluaran pemulihan berkas bukan angka: {:?}", out.trim()))?;
    Ok(FsReset { files, members })
}

/// Daftar `sha256  path` berkas `public/files` dan `private/files` site (tanpa `.temp-*`), satu baris per berkas,
/// format `sha256sum` dan `fixtures/files-v4.sha256`.
pub fn manifest(side: &FsSide, site_dir: &Path) -> Result<String, String> {
    run_script("docker", side, site_dir, MANIFEST_SCRIPT, &[], None)
}

/// Anggota tar yang sah: berkas biasa atau direktori, path relatif di bawah `public/files` atau `private/files`, tanpa
/// komponen `..`. Mengembalikan jumlah anggota.
pub fn check_tar(tar: &Path) -> Result<usize, String> {
    let out = run(
        Command::new("tar").arg("-tvf").arg(tar).env("LC_ALL", "C"),
        None,
    )
    .map_err(|e| format!("tar -tvf {}: {e}", tar.display()))?;
    let mut n = 0;
    for line in out.lines().filter(|l| !l.trim().is_empty()) {
        check_member_line(line)?;
        n += 1;
    }
    Ok(n)
}

/// Satu baris `tar -tvf` (`<mode> <owner>/<group> <size> <date> <time> <name>`).
fn check_member_line(line: &str) -> Result<(), String> {
    let kind = line.chars().next().unwrap_or('?');
    if kind != '-' && kind != 'd' {
        return Err(format!("anggota tar bukan berkas biasa/direktori: {line}"));
    }
    let name = after_fields(line, 5).ok_or_else(|| format!("baris tar tidak dikenal: {line}"))?;
    check_member_name(name)
}

/// Sisa `line` sesudah `n` kolom berpemisah spasi (nama anggota boleh berspasi).
fn after_fields(line: &str, n: usize) -> Option<&str> {
    let mut rest = line.trim_start();
    for _ in 0..n {
        let i = rest.find(char::is_whitespace)?;
        rest = rest[i..].trim_start();
    }
    (!rest.is_empty()).then_some(rest)
}

/// Nama anggota tar: relatif, tanpa `..`, di bawah salah satu [`FILE_DIRS`] (direktori induk `public`/`private`
/// sendiri juga boleh).
pub fn check_member_name(name: &str) -> Result<(), String> {
    let n = name.strip_prefix("./").unwrap_or(name);
    let n = n.trim_end_matches('/');
    if n.is_empty() || n == "." {
        return Ok(());
    }
    if n.starts_with('/') || n.split('/').any(|c| c == ".." || c.is_empty()) {
        return Err(format!("nama anggota tar tidak sah: {name:?}"));
    }
    let ok = matches!(n, "public" | "private")
        || FILE_DIRS
            .iter()
            .any(|d| n == *d || n.strip_prefix(d).is_some_and(|r| r.starts_with('/')));
    if ok {
        Ok(())
    } else {
        Err(format!(
            "anggota tar di luar public/files dan private/files: {name:?}"
        ))
    }
}

/// Jalankan skrip pemulihan/manifest di sisi `side` dengan argumen `site_dir` lalu `args`; `stdin` = isi berkas.
fn run_script(
    docker: &str,
    side: &FsSide,
    site_dir: &Path,
    script: &str,
    args: &[&str],
    stdin: Option<&Path>,
) -> Result<String, String> {
    let dir = site_dir
        .to_str()
        .ok_or_else(|| format!("path site bukan UTF-8: {}", site_dir.display()))?;
    let mut cmd = match side {
        FsSide::Local => {
            if !site_dir.join("site_config.json").is_file() {
                return Err(format!(
                    "bukan direktori site (tanpa site_config.json): {dir}"
                ));
            }
            let mut c = Command::new("sh");
            c.arg("-c").arg(script).arg("sh").arg(dir);
            c
        }
        FsSide::OracleCompose { project } => {
            if !site_dir.starts_with(ORACLE_SITES_DIR) {
                return Err(format!(
                    "path site oracle di luar {ORACLE_SITES_DIR}: {dir}"
                ));
            }
            let mut c = Command::new(docker);
            c.args([
                "compose", "-p", project, "exec", "-T", "-u", "frappe", "backend",
            ])
            .arg("sh")
            .arg("-c")
            .arg(script)
            .arg("sh")
            .arg(dir);
            c
        }
    };
    cmd.args(args);
    run(&mut cmd, stdin)
}

/// Jalankan `cmd` berbatas [`FS_TIMEOUT`]; stdout bila status 0.
fn run(cmd: &mut Command, stdin: Option<&Path>) -> Result<String, String> {
    let input = match stdin {
        Some(p) => {
            Stdio::from(std::fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()))?)
        }
        None => Stdio::null(),
    };
    let mut child = cmd
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{:?}: {e}", cmd.get_program()))?;
    // Pembaca stdout/stderr di thread supaya pipa penuh tidak menahan proses.
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let out_t = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(p) = out_pipe.as_mut() {
            let _ = p.read_to_end(&mut s);
        }
        s
    });
    let err_t = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(p) = err_pipe.as_mut() {
            let _ = p.read_to_end(&mut s);
        }
        s
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if start.elapsed() >= FS_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("batas waktu {} dtk", FS_TIMEOUT.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let out = out_t.join().unwrap_or_default();
    let err = err_t.join().unwrap_or_default();
    if !status.success() {
        let msg: String = String::from_utf8_lossy(&err).chars().take(400).collect();
        return Err(format!("status {status}: {}", msg.trim()));
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// File kunci oracle (`KARAT_ORACLE_LOCK` atau [`ORACLE_LOCK_DEFAULT`]), sama dengan `scripts/harness.sh`.
pub fn oracle_lock_path() -> PathBuf {
    std::env::var_os("KARAT_ORACLE_LOCK")
        .filter(|v| !v.is_empty())
        .map_or_else(|| PathBuf::from(ORACLE_LOCK_DEFAULT), PathBuf::from)
}

/// Benar bila proses ini membawa token jendela oracle yang sedang aktif (`KARAT_ORACLE_WINDOW` sama dengan `token=`
/// di `<kunci>.window` dan proses penahannya hidup), sama dengan `scripts/harness.sh: inside_oracle_window`. Pemanggil
/// `File::lock_shared` (M4-D21 a) tidak mengambil kunci bersama bila benar, karena kunci eksklusif dipegang jendelanya
/// sendiri.
pub fn inside_oracle_window() -> bool {
    let Some(want) = std::env::var("KARAT_ORACLE_WINDOW")
        .ok()
        .filter(|v| !v.is_empty())
    else {
        return false;
    };
    let mut state = oracle_lock_path().into_os_string();
    state.push(".window");
    let Ok(text) = std::fs::read_to_string(PathBuf::from(state)) else {
        return false;
    };
    window_matches(&text, &want, |pid| {
        Path::new(&format!("/proc/{pid}")).exists()
    })
}

/// Proyek compose oracle hidup (`oracle/compose.yaml`, `scripts/harness.sh: compose`).
pub const LIVE_ORACLE_PROJECT: &str = "karat-oracle";

/// Awalan nama DB milik Karat (DB tahap, gerbang, CI, pristine, OE; M5-D6). DB lain di server MariaDB 3320 dianggap
/// DB site oracle hidup.
pub const KARAT_DB_PREFIX: &str = "karat_";

/// Sasaran tulis harness yang mungkin oracle hidup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveOracleTarget<'a> {
    /// Nama DB di server MariaDB oracle (`reset-db`, pemulihan DB).
    Db(&'a str),
    /// Proyek `docker compose -p` (`FLUSHALL` `redis-cache`, reset berkas `backend`).
    Compose(&'a str),
}

impl LiveOracleTarget<'_> {
    /// Benar bila sasaran ini oracle hidup.
    pub fn is_live(&self) -> bool {
        match self {
            LiveOracleTarget::Db(db) => is_live_oracle_db(db),
            LiveOracleTarget::Compose(p) => p.trim().eq_ignore_ascii_case(LIVE_ORACLE_PROJECT),
        }
    }
}

/// Benar bila `db` bukan DB milik Karat ([`KARAT_DB_PREFIX`]), jadi diperlakukan sebagai DB site oracle hidup
/// (nama acak `bench new-site`, mis. `_3e18…`). Nama kosong juga dianggap hidup (tidak pernah boleh ditulis).
pub fn is_live_oracle_db(db: &str) -> bool {
    !db.starts_with(KARAT_DB_PREFIX)
}

/// Pagar oracle hidup (M5-D18 h butir 1): `what` terhadap `target` hanya boleh di dalam jendela sendiri. Galat memuat
/// `TIDAK-DIJALANKAN`; pemanggil wajib berhenti sebelum menjalankan perintah apa pun.
pub fn live_oracle_guard(
    target: &LiveOracleTarget<'_>,
    what: &str,
    inside_window: bool,
) -> Result<(), String> {
    if !target.is_live() || inside_window {
        return Ok(());
    }
    let t = match target {
        LiveOracleTarget::Db(db) => format!("DB oracle hidup `{db}`"),
        LiveOracleTarget::Compose(p) => format!("proyek compose oracle hidup `{p}`"),
    };
    Err(format!(
        "TIDAK-DIJALANKAN: {what} terhadap {t} di luar jendela oracle (M5-D18 h; hanya agen gerbang di dalam \
         oracle_window_begin, token KARAT_ORACLE_WINDOW)"
    ))
}

/// [`live_oracle_guard`] dengan keadaan jendela proses ini ([`inside_oracle_window`]).
pub fn guard_live_oracle(target: &LiveOracleTarget<'_>, what: &str) -> Result<(), String> {
    live_oracle_guard(target, what, inside_oracle_window())
}

/// Penanda kotor oracle (`<kunci>.dirty`, M5-D5 k), sama dengan `scripts/harness.sh: oracle_is_dirty`.
pub fn oracle_dirty_path() -> PathBuf {
    dirty_path_of(&oracle_lock_path())
}

/// `<kunci>.dirty` untuk file kunci `lock`.
pub fn dirty_path_of(lock: &Path) -> PathBuf {
    let mut p = lock.as_os_str().to_owned();
    p.push(".dirty");
    PathBuf::from(p)
}

/// Isi `<kunci>.window` cocok dengan token `want` dan pid penahannya hidup menurut `alive`.
fn window_matches(state: &str, want: &str, alive: impl Fn(&str) -> bool) -> bool {
    let get = |k: &str| {
        state
            .lines()
            .find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix('=')))
    };
    match (get("token"), get("pid")) {
        (Some(t), Some(pid)) => {
            t == want && !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()) && alive(pid)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn nama_anggota_tar() {
        for ok in [
            "public/files/a.txt",
            "./private/files/kt4/b.png",
            "public/",
            "./",
            "private/files/",
            "public/files/nama berspasi.txt",
        ] {
            assert!(check_member_name(ok).is_ok(), "{ok}");
        }
        for bad in [
            "/etc/passwd",
            "public/files/../../site_config.json",
            "site_config.json",
            "public/filesx/a",
            "private/backups/x.sql",
            "public//files/a",
        ] {
            assert!(check_member_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn baris_tar_verbose() {
        assert!(
            check_member_line("-rw-rw-r-- 0/0 5 1970-01-01 00:00 public/files/a b.txt").is_ok()
        );
        assert!(check_member_line("drwxr-xr-x 0/0 0 1970-01-01 00:00 private/files/").is_ok());
        let e =
            check_member_line("lrwxrwxrwx 0/0 0 1970-01-01 00:00 public/files/l -> /etc/passwd")
                .unwrap_err();
        assert!(e.contains("bukan berkas biasa"), "{e}");
        assert!(
            check_member_line("hrw-r--r-- 0/0 0 1970-01-01 00:00 public/files/h link to x")
                .is_err()
        );
    }

    #[test]
    fn token_jendela() {
        let st = "pid=123\ntoken=w1-2-3\nlabel=G1\nsince=x\n";
        assert!(window_matches(st, "w1-2-3", |p| p == "123"));
        assert!(!window_matches(st, "w1-2-4", |_| true));
        assert!(!window_matches(st, "w1-2-3", |_| false));
        assert!(!window_matches("token=w1-2-3\n", "w1-2-3", |_| true));
        assert!(!window_matches("pid=1;x\ntoken=a\n", "a", |_| true));
    }

    #[test]
    fn pagar_oracle_hidup() {
        let live = [
            LiveOracleTarget::Db("_3e181f3821d6dfc2"),
            LiveOracleTarget::Db(""),
            LiveOracleTarget::Db("oracle"),
            LiveOracleTarget::Compose("karat-oracle"),
            LiveOracleTarget::Compose(" KARAT-ORACLE "),
        ];
        for t in live {
            assert!(t.is_live(), "{t:?}");
            let e = live_oracle_guard(&t, "reset-db", false).unwrap_err();
            assert!(e.starts_with("TIDAK-DIJALANKAN: reset-db"), "{e}");
            assert!(live_oracle_guard(&t, "reset-db", true).is_ok(), "{t:?}");
        }
        for t in [
            LiveOracleTarget::Db("karat_m5s02_oe"),
            LiveOracleTarget::Db("karat_difftest"),
            LiveOracleTarget::Db("karat_m5s02_s4t"),
            LiveOracleTarget::Compose("karat-m5-s02-oe"),
        ] {
            assert!(!t.is_live(), "{t:?}");
            assert!(live_oracle_guard(&t, "reset-db", false).is_ok(), "{t:?}");
        }
        assert_eq!(
            dirty_path_of(Path::new("/tmp/x.lock")),
            PathBuf::from("/tmp/x.lock.dirty")
        );
    }

    /// Sisi lokal: isi lama dibuang, tar diekstrak, dan direktori berkas bisa ditulis uid lain (OE, M5 S9) walau tar
    /// membawa mode 755.
    #[test]
    fn sisi_lokal_direktori_berkas_terbuka() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!(
            "karat-fsrestore-lokal-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let src = base.join("src");
        std::fs::create_dir_all(src.join("public/files")).unwrap();
        std::fs::create_dir_all(src.join("private/files")).unwrap();
        std::fs::write(src.join("public/files/a.txt"), "a").unwrap();
        for d in ["public/files", "private/files"] {
            std::fs::set_permissions(src.join(d), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let tar = base.join("files.tar");
        let ok = Command::new("tar")
            .arg("-cf")
            .arg(&tar)
            .arg("-C")
            .arg(&src)
            .args(["public/files", "private/files"])
            .status()
            .unwrap();
        assert!(ok.success());
        let site = base.join("site");
        std::fs::create_dir_all(site.join("public/files")).unwrap();
        std::fs::write(site.join("site_config.json"), "{}").unwrap();
        std::fs::write(site.join("public/files/sisa.txt"), "x").unwrap();
        let r = reset_files_with("docker", &FsSide::Local, &site, Some(&tar), false).unwrap();
        assert_eq!(r.files, 1);
        assert!(!site.join("public/files/sisa.txt").exists());
        assert!(site.join("public/files/a.txt").is_file());
        for d in ["public/files", "private/files"] {
            let mode = std::fs::metadata(site.join(d))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o777, "{d}: {mode:o}");
        }
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// Sisi oracle lewat program `docker` tiruan yang menjalankan `sh -c` lokal: susunan argumen
    /// `compose -p <proyek> exec -T -u frappe backend sh -c …` dan stdin tar diuji tanpa menyentuh oracle.
    #[test]
    fn sisi_oracle_lewat_docker_tiruan() {
        let base = std::env::temp_dir().join(format!(
            "karat-fsrestore-unit-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let bin = base.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let log = base.join("argv.txt");
        let docker = bin.join("docker");
        // Argumen 1-8 harus persis; sisanya (`sh -c SKRIP sh DIR …`) dijalankan lokal dengan DIR dipetakan ke $ROOT.
        std::fs::write(
            &docker,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$1 $2 $3 $4 $5 $6 $7 $8\" >>'{log}'\n\
                 [ \"$1 $2 $4 $5 $6 $7 $8\" = 'compose -p exec -T -u frappe backend' ] || exit 9\n\
                 shift 8\nscript=$3; dir=$5; shift 5\n\
                 exec sh -c \"$script\" sh '{root}'\"$dir\" \"$@\"\n",
                log = log.display(),
                root = base.join("root").display()
            ),
        )
        .unwrap();
        Command::new("chmod")
            .arg("+x")
            .arg(&docker)
            .status()
            .unwrap();
        let site = Path::new(ORACLE_SITES_DIR).join("oracle.localhost");
        let local = base.join("root").join(site.strip_prefix("/").unwrap());
        std::fs::create_dir_all(local.join("public/files")).unwrap();
        std::fs::write(local.join("site_config.json"), "{}").unwrap();
        std::fs::write(local.join("public/files/sisa.txt"), "x").unwrap();

        let side = FsSide::OracleCompose {
            project: "karat-oracle".into(),
        };
        // Tanpa token jendela: TIDAK-DIJALANKAN, docker tidak pernah dipanggil (M5-D18 h butir 1).
        let e = reset_files_with(docker.to_str().unwrap(), &side, &site, None, false).unwrap_err();
        assert!(e.contains("TIDAK-DIJALANKAN"), "{e}");
        assert!(!log.exists(), "docker terpanggil tanpa jendela");
        assert!(local.join("public/files/sisa.txt").exists());

        let r = reset_files_with(docker.to_str().unwrap(), &side, &site, None, true).unwrap();
        assert_eq!(
            r,
            FsReset {
                files: 0,
                members: 0
            }
        );
        assert!(!local.join("public/files/sisa.txt").exists());
        assert!(local.join("private/files").is_dir());
        let argv = std::fs::read_to_string(&log).unwrap();
        assert_eq!(
            argv.trim(),
            "compose -p karat-oracle exec -T -u frappe backend"
        );

        // Path di luar ORACLE_SITES_DIR ditolak sebelum docker dipanggil.
        let e = reset_files_with(
            docker.to_str().unwrap(),
            &side,
            Path::new("/tmp/x"),
            None,
            true,
        )
        .unwrap_err();
        assert!(e.contains("di luar"), "{e}");
        std::fs::remove_dir_all(&base).unwrap();
    }
}
