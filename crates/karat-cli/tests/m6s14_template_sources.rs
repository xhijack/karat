//! K-M6-94: templates made by users are only parsed and rendered in a child process. This test reads the source of all
//! crates and fails if the template engine gets a new caller; add it to the list only if its template source is an app
//! file, or if the code only runs in [`karat_core::render::Job::run`].

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::Path;

/// Files that use minijinja, and the number of places in them that parse text (not app files through a loader). The
/// text in `desk_page.rs` is a frappe page file, and in `www/env.rs` it is a constant.
const USERS: [(&str, usize); 10] = [
    ("karat-core/src/render/syntax.rs", 1),
    ("karat-desk/src/misc/desk_page.rs", 1),
    ("karat-desk/src/print/jinja.rs", 1),
    ("karat-desk/src/print/job.rs", 0),
    ("karat-desk/src/print/ops.rs", 0),
    ("karat-desk/src/print/rewrite.rs", 2),
    ("karat-desk/src/print/style.rs", 0),
    ("karat-desk/src/www/env.rs", 2),
    ("karat-desk/src/www/mod.rs", 0),
    ("karat-email/src/html.rs", 0),
];

/// The engine itself.
const ENGINE: [&str; 3] = [
    "karat-desk/src/print/jinja.rs",
    "karat-desk/src/print/ops.rs",
    "karat-desk/src/print/rewrite.rs",
];

/// The only other file that uses `print/jinja.rs`, and `syntax_error` besides [`SYNTAX`]: only in
/// [`karat_core::render::Job::run`].
const CHILD: &str = "karat-desk/src/print/job.rs";
const SYNTAX: &str = "karat-core/src/render/syntax.rs";
/// A method of its own that happens to have the same name.
const SAME_NAME: &str = "karat-desk/src/query_report/pyformat.rs";

/// What parses template text in minijinja 3; `machinery` is counted per import.
const PARSERS: [&str; 8] = [
    "template_from_str(",
    "template_from_named_str(",
    "render_str(",
    "render_named_str(",
    "add_template(",
    "add_template_owned(",
    "compile_expression",
    "machinery::",
];

/// File content without comments and without test modules. A test module may be in the middle of a file; the code after
/// it is still read.
fn code(source: &str) -> String {
    let mut out = String::new();
    let mut lines = source.lines().peekable();
    while let Some(line) = lines.next() {
        if line == "#[cfg(test)]" && lines.peek().is_some_and(|l| l.starts_with("mod ")) {
            // `mod x;`, or a block up to a closing brace at the start of a line.
            if lines.next().is_some_and(|l| l.ends_with('{')) {
                lines.by_ref().find(|l| *l == "}");
            }
        } else if !line.trim_start().starts_with("//") {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

#[test]
fn only_test_modules_are_removed() {
    let source = "a\n#[cfg(test)]\nmod x;\nb // c\n// d\n#[cfg(test)]\nmod y {\n    e\n}\nf\n";
    assert_eq!(code(source), "a\nb // c\nf\n");
}

fn sources(dir: &Path, root: &Path, out: &mut BTreeMap<String, String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap_or_default();
        if path.is_dir() {
            if name != "data" && name != "tests" {
                sources(&path, root, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") && name != "tests.rs" {
            let key = path.strip_prefix(root).unwrap().display().to_string();
            out.insert(key, code(&std::fs::read_to_string(&path).unwrap()));
        }
    }
}

#[test]
fn template_engine_only_in_registered_places() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = BTreeMap::new();
    sources(&root, &root, &mut files);
    // The template engine of the difftest scenarios, not minijinja.
    files.retain(|name, _| !name.starts_with("karat-difftest/"));
    assert!(files.len() > 100, "{}", files.len());

    let mut found = Vec::new();
    for (name, code) in &files {
        let parsers = PARSERS
            .iter()
            .map(|p| code.matches(p).count())
            .sum::<usize>();
        if parsers > 0 || code.contains("minijinja::") {
            found.push((name.as_str(), parsers));
        }
    }
    assert_eq!(found, USERS);
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let (mut engine, mut checker) = (Vec::new(), Vec::new());
    for (name, code) in &files {
        // The module is private, so only files in `print/` can use it, through any form of `use`.
        let is_engine = ENGINE.contains(&name.as_str());
        let is_print = name.starts_with("karat-desk/src/print/") && !is_engine;
        let code = code.replace("mod jinja;", "");
        let uses = |word: &str| code.split(|c| !is_word(c)).any(|w| w == word);
        if is_print && uses("jinja") {
            engine.push(name.as_str());
        }
        if name != SYNTAX && uses("syntax_error") {
            checker.push(name.as_str());
        }
    }
    assert_eq!(engine, [CHILD]);
    assert_eq!(checker, [CHILD, SAME_NAME]);
}
