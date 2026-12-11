//! Pemulihan berkas sisi Karat (H3, docs/m4/plan.md tahap S2): `fsrestore::reset_files` dengan `tar` lokal dan
//! `fsrestore::manifest`. Tanpa oracle, tanpa DB; direktori sementara di `std::env::temp_dir()`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_difftest::fsrestore::{FsReset, FsSide, check_tar, manifest, reset_files};
use std::path::{Path, PathBuf};
use std::process::Command;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!(
        "karat-fsrestore-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn write(p: &Path, body: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, body).unwrap();
}

/// Tar deterministik seperti `scripts/snapshot.sh` dari direktori `src` (berisi public/ dan private/).
fn make_tar(src: &Path, out: &Path) {
    let st = Command::new("tar")
        .args([
            "--sort=name",
            "--mtime=@0",
            "--owner=0",
            "--group=0",
            "--numeric-owner",
            "--exclude=.temp-*",
            "-cf",
        ])
        .arg(out)
        .arg("-C")
        .arg(src)
        .args(["public", "private"])
        .status()
        .unwrap();
    assert!(st.success());
}

#[test]
fn reset_mengosongkan_lalu_mengekstrak_snapshot() {
    let base = temp_dir("local");
    // Sumber snapshot berkas.
    let src = base.join("src");
    write(&src.join("public/files/kt4-public.txt"), b"publik\n");
    write(&src.join("private/files/kt4-private.txt"), b"privat\n");
    write(
        &src.join("private/files/kt4-folder/nested berspasi.txt"),
        b"x",
    );
    write(&src.join("private/files/.temp-sisa.txt"), b"temp");
    let tar = base.join("files.tar");
    make_tar(&src, &tar);
    // 2 dir induk + 2 dir files + 1 subdir + 3 berkas (.temp-* dikecualikan).
    assert_eq!(check_tar(&tar).unwrap(), 8);

    // Site Karat dengan berkas sisa uji (termasuk berkas titik dan direktori).
    let site = base.join("sites/karat.localhost");
    write(&site.join("site_config.json"), b"{}");
    write(&site.join("public/files/e2e-sisa.txt"), b"sisa");
    write(&site.join("private/files/.temp-e2e.txt"), b"temp");
    write(&site.join("private/files/e2e-dir/a.txt"), b"a");
    write(&site.join("private/backups/jangan-disentuh.sql"), b"b");

    let r = reset_files(&FsSide::Local, &site, Some(&tar)).unwrap();
    assert_eq!(
        r,
        FsReset {
            files: 3,
            members: 8
        }
    );
    assert!(!site.join("public/files/e2e-sisa.txt").exists());
    assert!(!site.join("private/files/.temp-e2e.txt").exists());
    assert!(!site.join("private/files/e2e-dir").exists());
    assert!(site.join("private/backups/jangan-disentuh.sql").exists());
    assert_eq!(
        std::fs::read(site.join("private/files/kt4-folder/nested berspasi.txt")).unwrap(),
        b"x"
    );

    // Manifest sama dengan sha256sum sumber (tanpa .temp-*), urut path.
    let m = manifest(&FsSide::Local, &site).unwrap();
    let lines: Vec<&str> = m.lines().collect();
    assert_eq!(lines.len(), 3, "{m}");
    assert!(
        lines[0].ends_with("  private/files/kt4-folder/nested berspasi.txt"),
        "{m}"
    );
    assert!(lines[1].ends_with("  private/files/kt4-private.txt"), "{m}");
    assert!(lines[2].ends_with("  public/files/kt4-public.txt"), "{m}");
    let want = Command::new("sha256sum")
        .arg("public/files/kt4-public.txt")
        .current_dir(&src)
        .output()
        .unwrap();
    assert_eq!(lines[2], String::from_utf8(want.stdout).unwrap().trim());

    // Berkas temp baru diabaikan manifest; reset tanpa tar mengosongkan saja.
    write(&site.join("public/files/.temp-x"), b"t");
    assert_eq!(manifest(&FsSide::Local, &site).unwrap(), m);
    let r = reset_files(&FsSide::Local, &site, None).unwrap();
    assert_eq!(
        r,
        FsReset {
            files: 0,
            members: 0
        }
    );
    assert!(site.join("public/files").is_dir() && site.join("private/files").is_dir());
    assert_eq!(manifest(&FsSide::Local, &site).unwrap(), "");
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn reset_menolak_bukan_site_dan_tar_berbahaya() {
    let base = temp_dir("tolak");
    // Direktori tanpa site_config.json tidak dikosongkan.
    let notsite = base.join("bukan-site");
    write(&notsite.join("public/files/a.txt"), b"a");
    let e = reset_files(&FsSide::Local, &notsite, None).unwrap_err();
    assert!(e.contains("bukan direktori site"), "{e}");
    assert!(notsite.join("public/files/a.txt").exists());

    // Tar dengan anggota di luar public/files dan private/files ditolak sebelum apa pun dihapus.
    let site = base.join("site");
    write(&site.join("site_config.json"), b"{}");
    write(&site.join("public/files/tetap.txt"), b"t");
    let src = base.join("src");
    write(&src.join("site_config.json"), b"{\"db_name\": \"x\"}");
    let tar = base.join("bad.tar");
    let st = Command::new("tar")
        .arg("-cf")
        .arg(&tar)
        .arg("-C")
        .arg(&src)
        .arg("site_config.json")
        .status()
        .unwrap();
    assert!(st.success());
    let e = reset_files(&FsSide::Local, &site, Some(&tar)).unwrap_err();
    assert!(e.contains("di luar public/files"), "{e}");
    assert!(site.join("public/files/tetap.txt").exists());
    assert_eq!(std::fs::read(site.join("site_config.json")).unwrap(), b"{}");

    // Symlink di tar ditolak.
    let lsrc = base.join("lsrc");
    std::fs::create_dir_all(lsrc.join("public/files")).unwrap();
    std::os::unix::fs::symlink("/etc/passwd", lsrc.join("public/files/l")).unwrap();
    let ltar = base.join("link.tar");
    let st = Command::new("tar")
        .arg("-cf")
        .arg(&ltar)
        .arg("-C")
        .arg(&lsrc)
        .arg("public")
        .status()
        .unwrap();
    assert!(st.success());
    let e = reset_files(&FsSide::Local, &site, Some(&ltar)).unwrap_err();
    assert!(e.contains("bukan berkas biasa"), "{e}");
    std::fs::remove_dir_all(&base).unwrap();
}
