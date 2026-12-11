//! `fs_check` (H2, docs/m4/plan.md tahap S3): keadaan berkas di direktori site kedua sisi setelah langkah.
//!
//! Upload `frappe/handler.py:upload_file` menulis berkas ke `sites/<site>/{public,private}/files`
//! (`frappe/core/doctype/file/file.py:File.save_file_on_filesystem`), dan penghapusan File menghapusnya setelah commit
//! (`file.py:File.on_trash`, `_delete_file_on_disk`). Efek itu tidak terlihat dari respons atau DB, jadi langkah
//! membandingkan keadaan berkasnya: ada/tidak ada dan `sha256` isinya.
//!
//! Sisi oracle dibaca lewat `docker compose -p <proyek> exec -T backend sh -c …` (hanya baca: `test -f` dan
//! `sha256sum`), sisi Karat dari direktori site lokal (`DIFFTEST_KARAT_SITES/<site>`, `sha256sum` lokal). Path berasal
//! dari skenario (biasanya nama berkas hasil `capture`) dan selalu relatif terhadap direktori site di bawah
//! `public/files` atau `private/files`.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Direktori berkas site yang boleh diperiksa.
pub const FILE_ROOTS: [&str; 2] = ["public/files/", "private/files/"];

/// Penanda keluaran skrip untuk berkas yang tidak ada.
const ABSENT: &str = "TIDAK-ADA";

/// Batas waktu satu pembacaan lokal.
const LOCAL_TIMEOUT: Duration = Duration::from_secs(15);

/// Pembaca palsu untuk uji runner: `(sisi, path relatif) -> sha256 atau None`.
pub type FakeFs = Arc<dyn Fn(usize, &str) -> Result<Option<String>, String> + Send + Sync>;

/// Sumber berkas satu sisi.
#[derive(Clone)]
pub enum FsSource {
    /// Direktori site lokal (Karat).
    Local {
        site_dir: PathBuf,
    },
    /// Direktori site di container `backend` proyek compose oracle (`crate::fsrestore::ORACLE_SITES_DIR/<host>`).
    OracleCompose {
        project: String,
        site_dir: String,
    },
    Fake(FakeFs),
}

impl std::fmt::Debug for FsSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FsSource::Local { site_dir } => write!(f, "Local({})", site_dir.display()),
            FsSource::OracleCompose { project, site_dir } => {
                write!(f, "OracleCompose({project}:{site_dir})")
            }
            FsSource::Fake(_) => f.write_str("Fake"),
        }
    }
}

/// Path `fs_check` sah: relatif, di bawah [`FILE_ROOTS`], tanpa `.`/`..`, tanpa kutip tunggal (dipakai di skrip
/// shell), tanpa karakter kontrol. Diperiksa `--check` (sebelum render) dan runner (sesudah render).
pub fn check_rel_path(rel: &str) -> Result<(), String> {
    if !FILE_ROOTS.iter().any(|r| rel.starts_with(r)) || FILE_ROOTS.contains(&rel) {
        return Err("path wajib di bawah public/files/ atau private/files/".to_owned());
    }
    if rel.contains('\'') || rel.chars().any(char::is_control) {
        return Err("path memuat kutip tunggal atau karakter kontrol".to_owned());
    }
    // `Path::components` membuang `.` di tengah path, jadi segmen diperiksa sendiri.
    let bad = rel.split('/').any(|seg| matches!(seg, "" | "." | ".."))
        || Path::new(rel)
            .components()
            .any(|c| !matches!(c, Component::Normal(_)));
    if bad {
        return Err("path tidak boleh memuat `.`, `..`, atau segmen kosong".to_owned());
    }
    Ok(())
}

/// `sha256` berkas `rel` di sisi `side` (indeks hanya untuk sumber palsu), atau `None` bila tidak ada.
pub async fn read_state(src: &FsSource, side: usize, rel: &str) -> Result<Option<String>, String> {
    check_rel_path(rel)?;
    match src {
        FsSource::Fake(f) => f(side, rel),
        FsSource::OracleCompose { project, site_dir } => {
            let script = state_script(site_dir, rel)?;
            let out = crate::oracle_jobs::docker_exec(project, "backend", &script).await?;
            parse_state(&out)
        }
        FsSource::Local { site_dir } => {
            let script = state_script(&site_dir.to_string_lossy(), rel)?;
            let out = tokio::task::spawn_blocking(move || run_local(&script))
                .await
                .map_err(|e| format!("fs_check: {e}"))??;
            parse_state(&out)
        }
    }
}

/// Skrip baca satu berkas: `sha256sum` atau penanda tidak ada. Direktori site wajib memuat `site_config.json`.
fn state_script(site_dir: &str, rel: &str) -> Result<String, String> {
    if site_dir.contains('\'') {
        return Err(format!("direktori site tidak valid: {site_dir}"));
    }
    Ok(format!(
        "set -eu; cd '{site_dir}'; [ -f site_config.json ] || {{ echo 'bukan direktori site: {site_dir}' >&2; exit 3; }}; \
         if [ -f '{rel}' ]; then sha256sum '{rel}'; elif [ -e '{rel}' ]; then echo 'bukan berkas biasa' >&2; exit 4; \
         else echo {ABSENT}; fi"
    ))
}

fn run_local(script: &str) -> Result<String, String> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("sh")
        .args(["-c", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("sh: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() >= LOCAL_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("sh: batas waktu {} dtk", LOCAL_TIMEOUT.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => return Err(format!("sh: {e}")),
        }
    }
    let out = child.wait_with_output().map_err(|e| format!("sh: {e}"))?;
    if !out.status.success() {
        let err: String = String::from_utf8_lossy(&out.stderr)
            .chars()
            .take(300)
            .collect();
        return Err(format!("status {}: {}", out.status, err.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Keluaran skrip: `<sha256>  <path>` atau [`ABSENT`].
fn parse_state(out: &str) -> Result<Option<String>, String> {
    let line = out.trim();
    if line == ABSENT {
        return Ok(None);
    }
    let hash = line.split_whitespace().next().unwrap_or_default();
    if hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        Ok(Some(hash.to_owned()))
    } else {
        Err(format!("keluaran sha256sum tidak dikenal: {line:?}"))
    }
}

/// Ringkasan keadaan untuk laporan.
pub fn describe(s: &Option<String>) -> String {
    match s {
        Some(h) => format!("sha256 {h}"),
        None => "tidak ada".to_owned(),
    }
}

/// Bandingkan keadaan kedua sisi dengan harapan entri (`path` = path skenario sebelum render, untuk laporan).
/// Tanpa `sha256`/`absent`, berkas wajib ada di kedua sisi dengan isi sama.
pub fn compare(
    path: &str,
    want_sha: Option<&str>,
    absent: bool,
    states: [&Option<String>; 2],
    labels: [&str; 2],
) -> Vec<String> {
    let mut lines = Vec::new();
    if states[0] != states[1] {
        lines.push(format!(
            "fs[{path}]: {}={} {}={}",
            labels[0],
            describe(states[0]),
            labels[1],
            describe(states[1])
        ));
    }
    for (label, st) in labels.iter().zip(states) {
        let ok = match (absent, want_sha, st) {
            (true, _, None) => true,
            (true, _, Some(_)) => false,
            (false, Some(w), Some(h)) => w == h,
            (false, None, Some(_)) => true,
            (false, _, None) => false,
        };
        if !ok {
            let want = if absent {
                "tidak ada".to_owned()
            } else if let Some(w) = want_sha {
                format!("sha256 {w}")
            } else {
                "ada".to_owned()
            };
            lines.push(format!(
                "fs[{path}] di {label}: diharapkan {want}, didapat {}",
                describe(st)
            ));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const H1: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    const H2: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn path_sah_dan_ditolak() {
        assert!(check_rel_path("private/files/e2e-1-a.txt").is_ok());
        assert!(check_rel_path("public/files/kt4-folder/ü ñ.png").is_ok());
        for bad in [
            "private/files/",
            "private/files",
            "/private/files/a",
            "private/files/../site_config.json",
            "private/files/./a",
            "private/files//a",
            "private/files/a'b",
            "private/files/a\nb",
            "site_config.json",
            "public/filesx/a",
        ] {
            assert!(check_rel_path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn keluaran_skrip() {
        assert_eq!(parse_state("TIDAK-ADA\n").unwrap(), None);
        assert_eq!(
            parse_state(&format!("{H1}  private/files/a.txt\n")).unwrap(),
            Some(H1.to_owned())
        );
        assert!(parse_state("oops").is_err());
    }

    #[test]
    fn perbandingan_kedua_sisi() {
        let (a, b) = (Some(H1.to_owned()), Some(H2.to_owned()));
        let labels = ["oracle", "karat"];
        assert!(compare("p", None, false, [&a, &a], labels).is_empty());
        let l = compare("p", None, false, [&a, &b], labels);
        assert_eq!(l, [format!("fs[p]: oracle=sha256 {H1} karat=sha256 {H2}")]);
        assert!(compare("p", None, true, [&None, &None], labels).is_empty());
        let l = compare("p", None, true, [&a, &None], labels);
        assert_eq!(l.len(), 2, "{l:?}");
        assert!(
            l[1].contains("diharapkan tidak ada, didapat sha256"),
            "{l:?}"
        );
        let l = compare("p", None, false, [&None, &None], labels);
        assert_eq!(
            l,
            [
                "fs[p] di oracle: diharapkan ada, didapat tidak ada",
                "fs[p] di karat: diharapkan ada, didapat tidak ada"
            ]
        );
        let l = compare("p", Some(H2), false, [&a, &a], labels);
        assert_eq!(l.len(), 2);
        assert!(compare("p", Some(H1), false, [&a, &a], labels).is_empty());
    }

    #[tokio::test]
    async fn sumber_lokal_membaca_berkas() {
        let dir = std::env::temp_dir().join(format!("karat-fsdiff-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("private/files")).unwrap();
        std::fs::write(dir.join("site_config.json"), "{}").unwrap();
        std::fs::write(dir.join("private/files/abc.txt"), "abc").unwrap();
        let src = FsSource::Local {
            site_dir: dir.clone(),
        };
        assert_eq!(
            read_state(&src, 1, "private/files/abc.txt").await.unwrap(),
            Some(H2.to_owned())
        );
        assert_eq!(
            read_state(&src, 1, "private/files/tidak.txt")
                .await
                .unwrap(),
            None
        );
        std::fs::create_dir_all(dir.join("private/files/sub")).unwrap();
        assert!(
            read_state(&src, 1, "private/files/sub")
                .await
                .unwrap_err()
                .contains("bukan berkas biasa")
        );
        let not_site = FsSource::Local {
            site_dir: dir.join("private"),
        };
        assert!(
            read_state(&not_site, 1, "private/files/abc.txt")
                .await
                .unwrap_err()
                .contains("bukan direktori site")
        );
        assert!(read_state(&src, 1, "../x").await.is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
