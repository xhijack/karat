//! `karat new` and `karat new-app` through the binary (M6 S20). The resulting project is not compiled here; that, and
//! installing the app on a site, is done by `scripts/m6-acceptance5.sh`.

#![allow(clippy::unwrap_used)]

use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const REV: &str = "0123456789abcdef0123456789abcdef01234567";

struct Work(PathBuf);

impl Work {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("karat-m6s20-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Work(dir)
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn karat(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_karat"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

#[track_caller]
fn ok(dir: &Path, args: &[&str]) -> String {
    let out = karat(dir, args);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {err}");
    String::from_utf8(out.stdout).unwrap()
}

/// Exit code 2 (usage error) and its message.
#[track_caller]
fn refused(dir: &Path, args: &[&str]) -> String {
    let out = karat(dir, args);
    assert_eq!(out.status.code(), Some(2), "{args:?}");
    assert!(out.stdout.is_empty(), "{args:?}");
    String::from_utf8(out.stderr).unwrap()
}

/// All files under `dir` with their content, sorted.
fn files(dir: &Path) -> Vec<(String, String)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let name = path.strip_prefix(root).unwrap().to_str().unwrap();
                out.push((name.to_owned(), std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

fn paths(files: &[(String, String)]) -> Vec<&str> {
    files.iter().map(|(path, _)| path.as_str()).collect()
}

#[test]
fn project_and_app() {
    let work = Work::new("project");
    let stdout = ok(&work.0, &["new", "demo", "--karat-rev", REV]);
    assert!(stdout.contains("cargo build --release"), "{stdout}");
    let dir = work.0.join("demo");
    let project = files(&dir);
    assert_eq!(
        paths(&project),
        [
            ".gitignore",
            "Cargo.lock",
            "Cargo.toml",
            "README.md",
            "rust-toolchain.toml",
            "sites/common_site_config.json",
            "src/main.rs",
        ]
    );
    // The dependency and toolchain versions that this repo tests.
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for name in ["Cargo.lock", "rust-toolchain.toml"] {
        let same =
            std::fs::read(repo.join(name)).unwrap() == std::fs::read(dir.join(name)).unwrap();
        assert!(same, "{name}");
    }
    let config = std::fs::read(dir.join("sites/common_site_config.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<Json>(&config).unwrap(),
        json!({
            "db_host": "127.0.0.1",
            "db_port": 3306,
            "redis_cache": "redis://127.0.0.1:6379",
            "redis_queue": "redis://127.0.0.1:6379",
        })
    );

    let stdout = ok(&dir, &["new-app", "Guest Book"]);
    assert!(stdout.contains("install-app guest_book"), "{stdout}");
    assert_eq!(
        paths(&files(&dir.join("apps"))),
        [
            "guest_book/Cargo.toml",
            "guest_book/build.rs",
            "guest_book/guest_book/guest_book/doctype/guest_book_note/guest_book_note.json",
            "guest_book/guest_book/modules.txt",
            "guest_book/guest_book/patches.txt",
            "guest_book/src/api.rs",
            "guest_book/src/lib.rs",
        ]
    );
    let package = dir.join("apps/guest_book/guest_book");
    let doctype = package.join("guest_book/doctype/guest_book_note/guest_book_note.json");
    let doctype: Json = serde_json::from_slice(&std::fs::read(doctype).unwrap()).unwrap();
    assert_eq!(doctype["name"], "Guest Book Note");
    assert_eq!(doctype["module"], "Guest Book");
    let modules = std::fs::read_to_string(package.join("modules.txt")).unwrap();
    assert_eq!(modules, "Guest Book\n");

    // Cargo reads both manifests, and the app becomes a workspace member.
    let out = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--offline", "--format-version=1"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let metadata: Json = serde_json::from_slice(&out.stdout).unwrap();
    let mut names: Vec<&str> = metadata["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["demo", "guest_book"]);
}

/// A clone of the project has its MariaDB and Redis addresses, but not the site secrets, logs, and lock files.
#[test]
fn files_ignored_by_git() {
    let work = Work::new("git");
    ok(&work.0, &["new", "demo", "--karat-rev", REV]);
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(work.0.join("demo"))
            // Set by Git when this test runs from a repo hook.
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {err}");
        String::from_utf8(out.stdout).unwrap()
    };
    git(&["init", "-q"]);
    let ignored = git(&[
        "check-ignore",
        "Cargo.lock",
        "apps/satu/satu/satu/doctype/satu_note/satu_note.json",
        "archived/sites/a.localhost/site_config.json",
        "config/site_config.lock",
        "logs/setup-wizard.log",
        "sites/common_site_config.json",
        "sites/a.localhost/site_config.json",
        "sites/a.localhost/private/files/x.txt",
        "src/main.rs",
        "target/release/karat",
    ]);
    assert_eq!(
        ignored.lines().collect::<Vec<_>>(),
        [
            "archived/sites/a.localhost/site_config.json",
            "config/site_config.lock",
            "logs/setup-wizard.log",
            "sites/a.localhost/site_config.json",
            "sites/a.localhost/private/files/x.txt",
            "target/release/karat",
        ]
    );
}

#[test]
fn rejection_writes_nothing() {
    let work = Work::new("tolak");
    let message = refused(&work.0, &["new", "../demo", "--karat-rev", REV]);
    assert!(message.contains("invalid"), "{message}");
    let message = refused(&work.0, &["new-app", "satu"]);
    assert!(message.contains("karat new"), "{message}");
    assert_eq!(std::fs::read_dir(&work.0).unwrap().count(), 0);

    ok(&work.0, &["new", "demo", "--karat-rev", REV]);
    let dir = work.0.join("demo");
    std::fs::write(
        dir.join("src/main.rs"),
        "// karat:apps, changed by the user\n",
    )
    .unwrap();
    ok(&dir, &["new-app", "satu"]);
    let before = files(&work.0);
    let message = refused(&work.0, &["new", "demo", "--karat-rev", REV]);
    assert!(message.contains("demo already exists"), "{message}");
    for name in ["satu", "demo", "frappe", "Core", "2x", "../x"] {
        refused(&dir, &["new-app", name]);
    }
    assert!(files(&work.0) == before);
}
