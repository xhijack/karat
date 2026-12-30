//! The dependency registry `docs/deps.md` is in sync with the `Cargo.toml` of every crate (review finding RULE2-6: the
//! column "Dipakai di" did not name karat-perm and karat-auth for the dependencies that M2 added to those crates).
//!
//! Every external dependency (not `path = ...`) in `[dependencies]`, `[dev-dependencies]`, and `[build-dependencies]`
//! of the `Cargo.toml` of every workspace member (including nested crates such as `karat-sdk/karat`) must have a row in
//! the table of `docs/deps.md` whose "Dipakai di" column names that crate (annotations such as `(dev)` and `(serde)`,
//! or the prefix `bin`, are allowed).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Splits at top-level commas (a comma inside parentheses is not a separator).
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

/// The name at the start of the text: up to a space, `(`, or a backtick.
fn lead_name(s: &str) -> String {
    s.trim()
        .trim_start_matches("bin ")
        .split([' ', '(', '`'])
        .next()
        .unwrap_or("")
        .to_owned()
}

/// Dependency -> crates named in the "Dipakai di" column (all rows combined).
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

/// Directories of the workspace members according to `members` in the root `Cargo.toml`: an exact path or `<dir>/*`
/// (every subdirectory with a `Cargo.toml`). Any other pattern fails instead of being skipped.
fn members() -> Vec<PathBuf> {
    let text = std::fs::read_to_string(root().join("Cargo.toml")).unwrap();
    let list = text
        .split_once("\nmembers = [")
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(list, _)| list)
        .expect("members in the workspace Cargo.toml");
    let mut dirs = BTreeSet::new();
    for item in list
        .lines()
        .flat_map(|l| l.split('#').next().unwrap().split(','))
    {
        let item = item.trim().trim_matches('"');
        if item.is_empty() {
            continue;
        }
        let Some(parent) = item.strip_suffix("/*") else {
            assert!(
                !item.contains(['*', '?', '[']),
                "unknown members pattern {item:?}"
            );
            assert!(
                root().join(item).join("Cargo.toml").is_file(),
                "{item} without Cargo.toml"
            );
            dirs.insert(root().join(item));
            continue;
        };
        dirs.extend(
            std::fs::read_dir(root().join(parent))
                .unwrap()
                .map(|e| e.unwrap().path())
                .filter(|p| p.join("Cargo.toml").is_file()),
        );
    }
    dirs.into_iter().collect()
}

/// (crate, external dependency) from the `Cargo.toml` of every workspace member.
fn manifests() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for dir in members() {
        let krate = dir.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        assert!(
            text.contains(&format!("\nname = \"{krate}\"\n")),
            "{}: the package name must equal its directory",
            dir.display()
        );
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
fn every_crate_dependency_recorded_in_deps_md() {
    let reg = registry();
    let deps = manifests();
    assert!(deps.len() > 50, "Cargo.toml is unreadable: {deps:?}");
    // Nested crates are read too: the facade `crates/karat-sdk/karat`.
    assert!(deps.iter().any(|(krate, _)| krate == "karat"), "{deps:?}");
    let missing: Vec<String> = deps
        .iter()
        .filter(|(krate, dep)| !reg.get(dep).is_some_and(|users| users.contains(krate)))
        .map(|(krate, dep)| format!("{dep} (used by {krate})"))
        .collect();
    assert!(
        missing.is_empty(),
        "dependencies without a user crate in the \"Dipakai di\" column of docs/deps.md:\n{}",
        missing.join("\n")
    );
}
