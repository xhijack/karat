//! Embedded frappe package = the vendored data byte for byte, including md5 (`migration_hash`,
//! `frappe/modules/import_file.py:calculate_hash`), and the directory rules of [`Pack`].

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_upstream::{Pack, frappe_app, md5_hex, upstream_tag};
use std::path::{Path, PathBuf};

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("data")
}

/// Path manifest (`<sha256>  <path>`).
fn manifest() -> Vec<String> {
    std::fs::read_to_string(data().join("MANIFEST.sha256"))
        .unwrap()
        .lines()
        .map(|l| l.split_once("  ").unwrap().1.to_owned())
        .collect()
}

#[test]
fn content_and_md5_match_files() {
    let pack = frappe_app();
    let paths = manifest();
    assert_eq!(
        pack.entries().iter().map(|e| e.path).collect::<Vec<_>>(),
        paths
    );
    let mut gz = 0;
    for path in &paths {
        let want = std::fs::read(data().join("frappe").join(path)).unwrap();
        let entry = pack.stat(path).unwrap();
        assert_eq!(entry.size, want.len() as u64, "{path}");
        assert_eq!(pack.read(path).unwrap().as_ref(), want, "{path}");
        assert_eq!(pack.md5_hex(path).unwrap(), md5_hex(&want), "{path}");
        assert_eq!(pack.read_gz(path).is_some(), entry.gz, "{path}");
        gz += usize::from(entry.gz);
    }
    assert!(
        gz > paths.len() / 2,
        "most text files get smaller with gzip"
    );
    let raw: u64 = pack.entries().iter().map(|e| e.size).sum();
    assert!(pack.stored_len() as u64 * 2 < raw);
}

/// The pinned checkout and the oracle's app sources (`var/apps`) contain the same bytes; skipped when they do not
/// exist.
#[test]
fn matches_reference_and_var_apps() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for dir in ["reference/frappe/frappe", "var/apps/frappe/frappe"] {
        let dir = root.join(dir);
        if !dir.join("__init__.py").is_file() {
            eprintln!("{} does not exist, skipped", dir.display());
            continue;
        }
        for entry in frappe_app().entries() {
            let bytes = std::fs::read(dir.join(entry.path)).unwrap();
            assert_eq!(
                frappe_app().md5_hex(entry.path).unwrap(),
                md5_hex(&bytes),
                "{}/{}",
                dir.display(),
                entry.path
            );
        }
    }
}

/// The list in the package = `EXCLUDE` in `scripts/vendor-upstream.sh` exactly; the contents are not carried, and all
/// of them exist in the pinned checkout (when there is one).
#[test]
fn excluded_files_match_script() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = std::fs::read_to_string(repo.join("scripts/vendor-upstream.sh")).unwrap();
    let mut want: Vec<&str> = script
        .split_once("\nEXCLUDE=(\n")
        .unwrap()
        .1
        .split_once("\n)\n")
        .unwrap()
        .0
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            l.strip_prefix("\"frappe/")
                .and_then(|l| l.strip_suffix('"'))
                .unwrap_or_else(|| panic!("unknown EXCLUDE line: {l}"))
        })
        .collect();
    want.sort_unstable();
    assert!(want.contains(&"core/doctype/sms_log/sms_log.py"));
    assert_eq!(frappe_app().excluded(), want);
    let reference = repo.join("reference/frappe/frappe");
    for path in want {
        assert!(frappe_app().read(path).is_none(), "{path}");
        assert!(
            !reference.is_dir() || reference.join(path).is_file(),
            "{path}"
        );
    }
}

/// md5 of the empty string and "abc" (RFC 1321 A.5).
#[test]
fn md5_vectors() {
    assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
}

#[test]
fn tag_and_version() {
    let init = frappe_app().read("__init__.py").unwrap();
    let init = String::from_utf8_lossy(&init);
    let version = init
        .lines()
        .find_map(|l| l.strip_prefix("__version__ = \"")?.strip_suffix('"'))
        .unwrap();
    assert_eq!(upstream_tag(), format!("v{version}"));
}

fn listed(pack: &Pack, dir: &str) -> Vec<String> {
    pack.list_dir(dir)
        .unwrap()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// `list_dir` = names of the direct entries of the vendored tree, lexicographic, for every directory.
#[test]
fn list_dir_matches_tree() {
    let pack = frappe_app();
    let mut dirs = vec![String::new()];
    let mut seen = 0;
    while let Some(dir) = dirs.pop() {
        seen += 1;
        let mut want: Vec<String> = Vec::new();
        for entry in std::fs::read_dir(data().join("frappe").join(&dir)).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            if entry.path().is_dir() {
                dirs.push(if dir.is_empty() {
                    name.clone()
                } else {
                    format!("{dir}/{name}")
                });
            }
            want.push(name);
        }
        want.sort();
        assert_eq!(listed(pack, &dir), want, "{dir:?}");
        assert!(pack.is_dir(&dir));
        assert!(pack.stat(&dir).is_none());
    }
    assert!(seen > 500, "{seen}");
}

#[test]
fn not_a_directory_and_missing() {
    let pack = frappe_app();
    for path in ["hooks.py", "cor", "core/", "/core", "../core", "tidak/ada"] {
        assert!(!pack.is_dir(path), "{path:?}");
        assert!(pack.list_dir(path).is_none(), "{path:?}");
    }
    for path in ["core", "", "HOOKS.py", "/hooks.py", "hooks.py/"] {
        assert!(pack.read(path).is_none(), "{path:?}");
        assert!(pack.md5_hex(path).is_none(), "{path:?}");
    }
}
