//! Registri dependency `docs/deps.md` sinkron dengan `Cargo.toml` setiap crate (temuan review RULE2-6: kolom
//! "Dipakai di" tidak menyebut karat-perm dan karat-auth untuk dependency yang M2 tambahkan ke crate itu).
//!
//! Setiap dependency eksternal (bukan `path = ...`) di `[dependencies]`, `[dev-dependencies]`, dan
//! `[build-dependencies]` `crates/*/Cargo.toml` wajib punya baris di tabel `docs/deps.md` yang kolom "Dipakai di"-nya
//! menyebut crate itu (anotasi seperti `(dev)`, `(serde)`, atau awalan `bin` boleh).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Pecah di koma tingkat atas (koma di dalam kurung bukan pemisah).
fn split_top(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(cur.trim().to_owned());
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_owned());
    }
    out
}

/// Nama di awal teks: sampai spasi, `(`, atau backtick.
fn lead_name(s: &str) -> String {
    s.trim()
        .trim_start_matches("bin ")
        .split([' ', '(', '`'])
        .next()
        .unwrap_or("")
        .to_owned()
}

/// Dependency -> crate yang disebut di kolom "Dipakai di" (gabungan semua baris).
fn registry() -> BTreeMap<String, BTreeSet<String>> {
    let text = std::fs::read_to_string(root().join("docs/deps.md")).unwrap();
    let mut map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("| ") else {
            continue;
        };
        let cells: Vec<&str> = rest.split(" | ").collect();
        if cells.len() < 3 || cells[0] == "Crate" || cells[0].starts_with("---") {
            continue;
        }
        let users: BTreeSet<String> = split_top(cells[1]).iter().map(|u| lead_name(u)).collect();
        for dep in split_top(cells[0]) {
            map.entry(lead_name(&dep))
                .or_default()
                .extend(users.iter().cloned());
        }
    }
    map
}

/// (crate, dependency eksternal) dari `Cargo.toml` setiap crate.
fn manifests() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root().join("crates"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.join("Cargo.toml").is_file())
        .collect();
    dirs.sort();
    for dir in dirs {
        let krate = dir.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        let mut in_deps = false;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_deps = matches!(
                    line,
                    "[dependencies]" | "[dev-dependencies]" | "[build-dependencies]"
                );
                continue;
            }
            if !in_deps || line.is_empty() || line.starts_with('#') || line.contains("path =") {
                continue;
            }
            let Some((key, _)) = line.split_once('=') else {
                continue;
            };
            let name = key.trim().trim_end_matches(".workspace").to_owned();
            out.push((krate.clone(), name));
        }
    }
    out
}

#[test]
fn setiap_dependency_crate_tercatat_di_deps_md() {
    let reg = registry();
    let deps = manifests();
    assert!(deps.len() > 50, "Cargo.toml tidak terbaca: {deps:?}");
    let missing: Vec<String> = deps
        .iter()
        .filter(|(krate, dep)| !reg.get(dep).is_some_and(|users| users.contains(krate)))
        .map(|(krate, dep)| format!("{dep} (dipakai {krate})"))
        .collect();
    assert!(
        missing.is_empty(),
        "dependency tanpa crate pemakai di kolom \"Dipakai di\" docs/deps.md:\n{}",
        missing.join("\n")
    );
}
