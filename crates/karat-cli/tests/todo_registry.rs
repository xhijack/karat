//! Definition of done M4 (M4-D23 a, `CLAUDE.md` "Tidak ada `TODO` tanpa nomor issue"): penanda komentar `TODO`
//! (pola `(//|#|/\*)\s*TODO\b`) di `crates/**/*.rs`, `scripts/`, dan `e2e/tests/` wajib memuat `#<n>` atau kata
//! `issue` di baris yang sama. Identifier seperti `TODO_HAS_PERMISSION` (`\b` gagal sebelum `_`) dan kutipan teks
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

/// `crates/**/*.rs`, `scripts/**`, dan `e2e/tests/**` tanpa `TODO` tak bernomor (M4-D23 a).
#[test]
fn tidak_ada_todo_tanpa_nomor_issue() {
    let root = root();
    let mut all = Vec::new();
    files(
        &root.join("crates"),
        &|p| p.extension().is_some_and(|x| x == "rs"),
        &mut all,
    );
    let crates = all.len();
    files(&root.join("scripts"), &|_| true, &mut all);
    files(&root.join("e2e/tests"), &|_| true, &mut all);
    assert!(
        crates > 50,
        "berkas .rs di crates/ tidak ditemukan ({crates})"
    );
    let mut errors = Vec::new();
    for f in all {
        let Ok(text) = std::fs::read_to_string(&f) else {
            // Berkas biner (bukan UTF-8) bukan sumber yang memuat komentar.
            continue;
        };
        for (no, line) in pelanggaran(&text) {
            let rel = f.strip_prefix(&root).unwrap_or(&f).display().to_string();
            errors.push(format!("{rel}:{no}: {line}"));
        }
    }
    assert!(
        errors.is_empty(),
        "penanda TODO tanpa `#<n>` atau kata `issue` (M4-D23 a, CLAUDE.md DoD):\n{}",
        errors.join("\n")
    );
}
