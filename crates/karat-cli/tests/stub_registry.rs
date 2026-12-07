//! Registri stub `docs/stubs.md` dan komentar `STUB S-<AREA>-NN` di kode sinkron dua arah (D-5; temuan review
//! RULE-DOC-7: klaim gate1 "dicek dua arah dengan grep" belum diuji mesin).
//!
//! Aturan yang diperiksa, hanya untuk `crates/*/src/**/*.rs` (uji boleh menyebut ID stub):
//!
//! 1. Setiap baris `| S-...-NN |` punya minimal satu komentar `STUB <ID>` per ID (daftar `STUB S-A-01, S-A-02`
//!    boleh; rentang `S-A-01..10` tidak dihitung, supaya `grep 'STUB S-A-05'` selalu menemukan tempatnya).
//! 2. Setiap ID di komentar `STUB` ada di registri.
//! 3. Setiap file yang memuat `STUB <ID>` disebut di kolom Lokasi baris itu (`{a,b}` diperluas; Lokasi
//!    `sama dengan S-X` memakai Lokasi baris S-X).
//! 4. Setiap file `.rs` di kolom Lokasi ada dan memuat komentar `STUB <ID>` untuk baris itu (kecuali baris
//!    `sama dengan`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// ID -> teks kolom Lokasi.
fn registry() -> BTreeMap<String, String> {
    let text = std::fs::read_to_string(root().join("docs/stubs.md")).unwrap();
    let mut rows = BTreeMap::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("| S-") else {
            continue;
        };
        let cells: Vec<&str> = rest.split(" | ").collect();
        let id = format!("S-{}", cells[0].trim());
        assert!(is_id(&id), "ID tidak valid di docs/stubs.md: {id}");
        let prev = rows.insert(id.clone(), cells[1].trim().to_owned());
        assert!(prev.is_none(), "ID ganda di docs/stubs.md: {id}");
    }
    rows
}

fn is_id(s: &str) -> bool {
    let mut parts = s.splitn(3, '-');
    let (Some("S"), Some(area), Some(num)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !area.is_empty()
        && area.bytes().all(|b| b.is_ascii_uppercase())
        && num.len() == 2
        && num.bytes().all(|b| b.is_ascii_digit())
}

/// ID yang ditandai di satu baris kode: `STUB S-A-01`, `STUB S-A-01, S-A-02` (rentang `..` tidak dihitung).
fn stub_ids(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(i) = rest.find("STUB S-") {
        let mut tail = &rest[i + 5..];
        loop {
            let end = tail
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .unwrap_or(tail.len());
            let id = &tail[..end];
            if !is_id(id) || tail[end..].starts_with("..") {
                break;
            }
            out.push(id.to_owned());
            match tail[end..].strip_prefix(", ") {
                Some(next) if next.starts_with("S-") => tail = next,
                _ => break,
            }
        }
        rest = &rest[i + 5..];
    }
    out
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.filter_map(Result::ok) {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// ID -> file (relatif ke root repo) yang memuat komentar `STUB <ID>`.
fn code_stubs() -> BTreeMap<String, BTreeSet<String>> {
    let mut files = Vec::new();
    for e in std::fs::read_dir(root().join("crates")).unwrap() {
        rust_files(&e.unwrap().path().join("src"), &mut files);
    }
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for f in files {
        let rel = f
            .strip_prefix(root())
            .unwrap()
            .to_string_lossy()
            .replace("\\", "/");
        let rel = rel.trim_start_matches("./").to_owned();
        for line in std::fs::read_to_string(&f).unwrap().lines() {
            for id in stub_ids(line) {
                out.entry(id).or_default().insert(rel.clone());
            }
        }
    }
    out
}

/// Path di kolom Lokasi (isi backtick sebelum `:`), `{a,b}` diperluas.
fn locations(cell: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (i, part) in cell.split('`').enumerate() {
        if i % 2 == 0 || !part.starts_with("crates/") {
            continue;
        }
        let path = part.split([':', ' ']).next().unwrap_or("");
        match (path.find('{'), path.find('}')) {
            (Some(a), Some(b)) if a < b => {
                for alt in path[a + 1..b].split(',') {
                    out.insert(format!("{}{}{}", &path[..a], alt, &path[b + 1..]));
                }
            }
            _ => {
                out.insert(path.to_owned());
            }
        }
    }
    out
}

fn resolved_locations(rows: &BTreeMap<String, String>, id: &str) -> BTreeSet<String> {
    let cell = &rows[id];
    match cell.strip_prefix("sama dengan ") {
        Some(rest) => {
            let target: String = rest.chars().take_while(|c| *c != ' ').collect();
            resolved_locations(rows, &target)
        }
        None => locations(cell),
    }
}

#[test]
fn parser_komentar_stub() {
    assert_eq!(stub_ids("// STUB S-HTTP-03: x"), ["S-HTTP-03"]);
    assert_eq!(
        stub_ids("// STUB S-BOOT-11, S-BOOT-12"),
        ["S-BOOT-11", "S-BOOT-12"]
    );
    assert!(stub_ids("//! STUB S-BOOT-01..16: x").is_empty());
    assert_eq!(
        stub_ids("(STUB S-DOC-04) dan STUB S-DOC-07."),
        ["S-DOC-04", "S-DOC-07"]
    );
    assert!(stub_ids("lihat S-QUERY-01").is_empty());
    assert_eq!(
        locations("`crates/a/src/{x,y}.rs` (komentar), `crates/b/src/z.rs:f`, `data/a.json`"),
        BTreeSet::from([
            "crates/a/src/x.rs".to_owned(),
            "crates/a/src/y.rs".to_owned(),
            "crates/b/src/z.rs".to_owned()
        ])
    );
}

#[test]
fn registri_dan_kode_sinkron_dua_arah() {
    let rows = registry();
    let code = code_stubs();
    let mut errors = Vec::new();
    for id in rows.keys() {
        if !code.contains_key(id) {
            errors.push(format!(
                "{id}: tidak ada komentar `STUB {id}` di crates/*/src"
            ));
        }
    }
    for (id, files) in &code {
        if !rows.contains_key(id) {
            errors.push(format!(
                "{id}: komentar STUB di {files:?} tanpa baris docs/stubs.md"
            ));
            continue;
        }
        let allowed = resolved_locations(&rows, id);
        for f in files {
            if !allowed.contains(f) {
                errors.push(format!(
                    "{id}: {f} memuat `STUB {id}` tetapi tidak di kolom Lokasi"
                ));
            }
        }
    }
    for (id, cell) in &rows {
        if cell.starts_with("sama dengan ") {
            continue;
        }
        for f in locations(cell).iter().filter(|f| f.ends_with(".rs")) {
            if !root().join(f).is_file() {
                errors.push(format!("{id}: Lokasi {f} tidak ada"));
            } else if !code.get(id).is_some_and(|files| files.contains(f)) {
                errors.push(format!("{id}: Lokasi {f} tanpa komentar `STUB {id}`"));
            }
        }
    }
    assert!(
        errors.is_empty(),
        "registri stub tidak sinkron:\n{}",
        errors.join("\n")
    );
}
