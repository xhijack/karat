//! Definition of done M4 (M4-D23 a, `CLAUDE.md` "Tidak ada `TODO` tanpa nomor issue"): penanda komentar `TODO`
//! (pola `(//|#|/\*)\s*TODO\b`) di `crates/**/*.rs`, `scripts/`, dan `e2e/tests/` wajib memuat `#<n>` atau kata
//! `issue` di baris yang sama. M5 (M5-D23 b, S24): juga `oracle/scripts/`, `oracle/apps/karat_fixtures/`, dan
//! `e2e/scripts/` ([`DIR_DIPINDAI`]). Identifier seperti `TODO_HAS_PERMISSION` (`\b` gagal sebelum `_`) dan kutipan teks
//! upstream di dalam string atau doc comment (`("TODO: …`, `//! TODO` tidak cocok karena `!` bukan spasi) tidak
//! tertangkap pola itu.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Padanan regex `(//|#|/\*)\s*TODO\b`: penanda komentar, spasi opsional, lalu kata `TODO` yang berbatas kata.
fn penanda_todo(line: &str) -> bool {
    for (i, c) in line.char_indices() {
        let sesudah = match c {
            '/' if line[i + 1..].starts_with('/') || line[i + 1..].starts_with('*') => i + 2,
            '#' => i + 1,
            _ => continue,
        };
        let rest = line[sesudah..].trim_start();
        if let Some(tail) = rest.strip_prefix("TODO")
            && !tail.chars().next().is_some_and(is_word)
        {
            return true;
        }
    }
    false
}

/// Baris memuat `#<angka>` atau kata `issue` (huruf apa pun, berbatas kata).
fn bernomor_issue(line: &str) -> bool {
    let nomor = line.match_indices('#').any(|(i, _)| {
        line[i + 1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    });
    let lower = line.to_lowercase();
    let kata = lower.match_indices("issue").any(|(i, w)| {
        !lower[..i].chars().next_back().is_some_and(is_word)
            && !lower[i + w.len()..].chars().next().is_some_and(is_word)
    });
    nomor || kata
}

/// Pelanggaran satu teks berkas: `(nomor baris, isi baris)`.
fn pelanggaran(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| penanda_todo(l) && !bernomor_issue(l))
        .map(|(i, l)| (i + 1, l.trim().to_owned()))
        .collect()
}

/// Semua berkas di bawah `dir` (rekursif) yang lolos `pilih`; `node_modules` dan `target` dilewati.
fn files(dir: &Path, pilih: &dyn Fn(&Path) -> bool, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.filter_map(Result::ok) {
        let p = e.path();
        let name = e.file_name();
        if p.is_dir() {
            if name != "node_modules" && name != "target" {
                files(&p, pilih, out);
            }
        } else if pilih(&p) {
            out.push(p);
        }
    }
}

/// Direktori yang dipindai semua berkasnya (selain `crates/**/*.rs`): M4-D23 a (`scripts`, `e2e/tests`) dan M5-D23 b
/// (`oracle/scripts`, `oracle/apps/karat_fixtures`, `e2e/scripts`). Setiap direktori wajib ada dan tidak kosong,
/// supaya salah ketik atau pemindahan direktori tidak diam-diam mengecilkan cakupan.
const DIR_DIPINDAI: [&str; 5] = [
    "scripts",
    "e2e/tests",
    "oracle/scripts",
    "oracle/apps/karat_fixtures",
    "e2e/scripts",
];

/// Berkas yang dipindai di bawah akar `root`: `crates/**/*.rs` dan semua berkas [`DIR_DIPINDAI`]; juga jumlah berkas
/// per direktori (urutan sama dengan [`DIR_DIPINDAI`]).
fn berkas_dipindai(root: &Path) -> (Vec<PathBuf>, usize, Vec<usize>) {
    let mut all = Vec::new();
    files(
        &root.join("crates"),
        &|p| p.extension().is_some_and(|x| x == "rs"),
        &mut all,
    );
    let crates = all.len();
    let mut per_dir = Vec::new();
    for d in DIR_DIPINDAI {
        let sebelum = all.len();
        files(&root.join(d), &|_| true, &mut all);
        per_dir.push(all.len() - sebelum);
    }
    (all, crates, per_dir)
}

/// Pelanggaran semua berkas dipindai di bawah `root`: `<path relatif>:<baris>: <isi>`.
fn pelanggaran_tree(root: &Path, all: &[PathBuf]) -> Vec<String> {
    let mut errors = Vec::new();
    for f in all {
        let Ok(text) = std::fs::read_to_string(f) else {
            // Berkas biner (bukan UTF-8) bukan sumber yang memuat komentar.
            continue;
        };
        for (no, line) in pelanggaran(&text) {
            let rel = f.strip_prefix(root).unwrap_or(f).display().to_string();
            errors.push(format!("{rel}:{no}: {line}"));
        }
    }
    errors
}

/// Teks uji: `@` diganti `TODO`, supaya berkas ini sendiri tidak memuat penanda yang dipindai.
fn t(s: &str) -> String {
    s.replace('@', "TODO")
}

#[test]
fn pola_penanda_todo() {
    for ya in [
        "// @: port",
        "//@",
        "    /// @ port",
        "x = 1 # @",
        "#@",
        "/* @ */",
        "let a = 1; // @.",
        "// @(karat) lagi",
    ] {
        assert!(penanda_todo(&t(ya)), "{ya:?}");
    }
    for tidak in [
        "@_HAS_PERMISSION",
        "// @_HAS_PERMISSION",
        "//! @ dari upstream",
        "(\"@: kutipan upstream\")",
        "// @S",
        "// ini bukan todo",
        "# lihat @ di upstream",
        "/ @",
    ] {
        assert!(!penanda_todo(&t(tidak)), "{tidak:?}");
    }
    assert!(bernomor_issue(&t("// @ #12: port")));
    assert!(bernomor_issue(&t("# @ (Issue 7)")));
    assert!(bernomor_issue(&t("// @ lihat issue tracker")));
    assert!(!bernomor_issue(&t("// @ #a")));
    assert!(!bernomor_issue(&t("// @ issues")));
    assert!(!bernomor_issue(&t("// @ port")));
    let text = t("fn a() {}\n// @ port\n// @ #3 port\nlet @_X = 1;\n");
    assert_eq!(pelanggaran(&text), [(2, t("// @ port"))]);
}

/// `crates/**/*.rs` dan semua berkas [`DIR_DIPINDAI`] tanpa `TODO` tak bernomor (M4-D23 a, M5-D23 b).
#[test]
fn tidak_ada_todo_tanpa_nomor_issue() {
    let root = root();
    let (all, crates, per_dir) = berkas_dipindai(&root);
    assert!(
        crates > 50,
        "berkas .rs di crates/ tidak ditemukan ({crates})"
    );
    for (d, n) in DIR_DIPINDAI.iter().zip(&per_dir) {
        assert!(*n > 0, "direktori dipindai {d}/ kosong atau tidak ada");
    }
    let errors = pelanggaran_tree(&root, &all);
    assert!(
        errors.is_empty(),
        "penanda TODO tanpa `#<n>` atau kata `issue` (M4-D23 a, M5-D23 b, CLAUDE.md DoD):\n{}",
        errors.join("\n")
    );
}

/// Cakupan M5-D23 b: pohon sementara dengan satu pelanggaran per direktori dipindai (berkas `.py`, `.sh`, `.mjs`,
/// `.json` sembarang) dan satu berkas di luar cakupan (`oracle/compose.yaml`, `docs/`) harus melaporkan tepat berkas di
/// dalam cakupan.
#[test]
fn cakupan_direktori_m5() {
    let tmp = std::env::temp_dir().join(format!("karat-todo-registry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let tulis = |rel: &str, isi: &str| {
        let p = tmp.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, t(isi)).unwrap();
    };
    tulis("crates/a/src/lib.rs", "// @ port\n// @ #1 port\n");
    tulis("scripts/x.sh", "# @ port\n");
    tulis("e2e/tests/a.spec.ts", "// @ port\n");
    tulis("oracle/scripts/reset-db.sh", "echo 1 # @ port\n");
    tulis(
        "oracle/apps/karat_fixtures/karat_fixtures/hooks.py",
        "x = 1\n# @: pasang\n",
    );
    tulis("e2e/scripts/aggregate-methods.mjs", "/* @ */\n");
    tulis("oracle/compose.yaml", "# @ di luar cakupan\n");
    tulis("docs/a.md", "# @ di luar cakupan\n");
    let (all, crates, per_dir) = berkas_dipindai(&tmp);
    let mut got: Vec<String> = pelanggaran_tree(&tmp, &all)
        .into_iter()
        .map(|e| e.split(':').next().unwrap_or_default().to_owned())
        .collect();
    got.sort();
    let _ = std::fs::remove_dir_all(&tmp);
    assert_eq!(crates, 1);
    assert_eq!(per_dir, [1, 1, 1, 1, 1]);
    assert_eq!(
        got,
        [
            "crates/a/src/lib.rs",
            "e2e/scripts/aggregate-methods.mjs",
            "e2e/tests/a.spec.ts",
            "oracle/apps/karat_fixtures/karat_fixtures/hooks.py",
            "oracle/scripts/reset-db.sh",
            "scripts/x.sh",
        ]
    );
}
