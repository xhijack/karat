//! Definition of done M4 (M4-D23 a, `CLAUDE.md` "No `TODO` without an issue number"): a `TODO` comment marker (pattern
//! `(//|#|/\*)\s*TODO\b`) in `crates/**/*.rs`, `scripts/`, and `e2e/tests/` must contain `#<n>` or the word `issue` on
//! the same line. M5 (M5-D23 b, S24): also `oracle/scripts/`, `oracle/apps/karat_fixtures/`, and `e2e/scripts/`
//! ([`SCANNED_DIRS`]). The pattern does not catch identifiers such as `TODO_HAS_PERMISSION` (`\b` fails before `_`) or
//! quotes of upstream text inside a string or doc comment (`("TODO: …`, `//! TODO` does not match because `!` is not a
//! space).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Equivalent of the regex `(//|#|/\*)\s*TODO\b`: comment marker, optional spaces, then the word `TODO` on a word
/// boundary.
fn is_todo_marker(line: &str) -> bool {
    for (i, c) in line.char_indices() {
        let after = match c {
            '/' if line[i + 1..].starts_with('/') || line[i + 1..].starts_with('*') => i + 2,
            '#' => i + 1,
            _ => continue,
        };
        let rest = line[after..].trim_start();
        if let Some(tail) = rest.strip_prefix("TODO")
            && !tail.chars().next().is_some_and(is_word)
        {
            return true;
        }
    }
    false
}

/// Whether the line contains `#<number>` or the word `issue` (any case, on word boundaries).
fn has_issue_number(line: &str) -> bool {
    let number = line.match_indices('#').any(|(i, _)| {
        line[i + 1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    });
    let lower = line.to_lowercase();
    let word = lower.match_indices("issue").any(|(i, w)| {
        !lower[..i].chars().next_back().is_some_and(is_word)
            && !lower[i + w.len()..].chars().next().is_some_and(is_word)
    });
    number || word
}

/// Violations in the text of one file: `(line number, line content)`.
fn violations(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| is_todo_marker(l) && !has_issue_number(l))
        .map(|(i, l)| (i + 1, l.trim().to_owned()))
        .collect()
}

/// All files under `dir` (recursive) that pass `select`; `node_modules` and `target` are skipped.
fn files(dir: &Path, select: &dyn Fn(&Path) -> bool, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.filter_map(Result::ok) {
        let p = e.path();
        let name = e.file_name();
        if p.is_dir() {
            if name != "node_modules" && name != "target" {
                files(&p, select, out);
            }
        } else if select(&p) {
            out.push(p);
        }
    }
}

/// Directories in which every file is scanned (besides `crates/**/*.rs`): M4-D23 a (`scripts`, `e2e/tests`) and M5-D23
/// b (`oracle/scripts`, `oracle/apps/karat_fixtures`, `e2e/scripts`). Every directory must exist and must not be empty,
/// so that a typo or a moved directory does not silently shrink the coverage.
const SCANNED_DIRS: [&str; 5] = [
    "scripts",
    "e2e/tests",
    "oracle/scripts",
    "oracle/apps/karat_fixtures",
    "e2e/scripts",
];

/// Files scanned under `root`: `crates/**/*.rs` and every file of [`SCANNED_DIRS`]; also the number of files
/// per directory (same order as [`SCANNED_DIRS`]).
fn scanned_files(root: &Path) -> (Vec<PathBuf>, usize, Vec<usize>) {
    let mut all = Vec::new();
    files(
        &root.join("crates"),
        &|p| p.extension().is_some_and(|x| x == "rs"),
        &mut all,
    );
    let crates = all.len();
    let mut per_dir = Vec::new();
    for d in SCANNED_DIRS {
        let before = all.len();
        files(&root.join(d), &|_| true, &mut all);
        per_dir.push(all.len() - before);
    }
    (all, crates, per_dir)
}

/// Violations in all scanned files under `root`: `<relative path>:<line>: <content>`.
fn tree_violations(root: &Path, all: &[PathBuf]) -> Vec<String> {
    let mut errors = Vec::new();
    for f in all {
        let Ok(text) = std::fs::read_to_string(f) else {
            // A binary file (not UTF-8) is not a source that contains comments.
            continue;
        };
        for (no, line) in violations(&text) {
            let rel = f.strip_prefix(root).unwrap_or(f).display().to_string();
            errors.push(format!("{rel}:{no}: {line}"));
        }
    }
    errors
}

/// Test text: `@` is replaced with `TODO`, so that this file itself does not contain the marker being scanned for.
fn t(s: &str) -> String {
    s.replace('@', "TODO")
}

#[test]
fn todo_marker_pattern() {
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
        assert!(is_todo_marker(&t(ya)), "{ya:?}");
    }
    for not_marker in [
        "@_HAS_PERMISSION",
        "// @_HAS_PERMISSION",
        "//! @ dari upstream",
        "(\"@: kutipan upstream\")",
        "// @S",
        "// ini bukan todo",
        "# lihat @ di upstream",
        "/ @",
    ] {
        assert!(!is_todo_marker(&t(not_marker)), "{not_marker:?}");
    }
    assert!(has_issue_number(&t("// @ #12: port")));
    assert!(has_issue_number(&t("# @ (Issue 7)")));
    assert!(has_issue_number(&t("// @ lihat issue tracker")));
    assert!(!has_issue_number(&t("// @ #a")));
    assert!(!has_issue_number(&t("// @ issues")));
    assert!(!has_issue_number(&t("// @ port")));
    let text = t("fn a() {}\n// @ port\n// @ #3 port\nlet @_X = 1;\n");
    assert_eq!(violations(&text), [(2, t("// @ port"))]);
}

/// `crates/**/*.rs` and every file of [`SCANNED_DIRS`] have no `TODO` without a number (M4-D23 a, M5-D23 b).
#[test]
fn no_todo_without_issue_number() {
    let root = root();
    let (all, crates, per_dir) = scanned_files(&root);
    assert!(crates > 50, "no .rs files found in crates/ ({crates})");
    for (d, n) in SCANNED_DIRS.iter().zip(&per_dir) {
        assert!(*n > 0, "scanned directory {d}/ is empty or missing");
    }
    let errors = tree_violations(&root, &all);
    assert!(
        errors.is_empty(),
        "TODO markers without `#<n>` or the word `issue` (M4-D23 a, M5-D23 b, CLAUDE.md DoD):\n{}",
        errors.join("\n")
    );
}

/// Coverage of M5-D23 b: a temporary tree with one violation per scanned directory (arbitrary `.py`, `.sh`, `.mjs`,
/// `.json` files) and one file outside the coverage (`oracle/compose.yaml`, `docs/`) must report exactly the files
/// inside the coverage.
#[test]
fn m5_directory_coverage() {
    let tmp = std::env::temp_dir().join(format!("karat-todo-registry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let write_step = |rel: &str, content: &str| {
        let p = tmp.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, t(content)).unwrap();
    };
    write_step("crates/a/src/lib.rs", "// @ port\n// @ #1 port\n");
    write_step("scripts/x.sh", "# @ port\n");
    write_step("e2e/tests/a.spec.ts", "// @ port\n");
    write_step("oracle/scripts/reset-db.sh", "echo 1 # @ port\n");
    write_step(
        "oracle/apps/karat_fixtures/karat_fixtures/hooks.py",
        "x = 1\n# @: pasang\n",
    );
    write_step("e2e/scripts/aggregate-methods.mjs", "/* @ */\n");
    write_step("oracle/compose.yaml", "# @ di luar cakupan\n");
    write_step("docs/a.md", "# @ di luar cakupan\n");
    let (all, crates, per_dir) = scanned_files(&tmp);
    let mut got: Vec<String> = tree_violations(&tmp, &all)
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
