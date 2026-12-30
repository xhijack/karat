#![allow(clippy::unwrap_used)]

use super::*;
use std::fs::Permissions;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::time::SystemTime;

const REV: &str = "0123456789abcdef0123456789abcdef01234567";

fn new_args(name: &str, rev: Option<&str>) -> NewArgs {
    NewArgs {
        name: name.to_owned(),
        karat_git: REPOSITORY.to_owned(),
        karat_rev: rev.map(str::to_owned),
    }
}

fn app_args(name: &str) -> NewAppArgs {
    NewAppArgs {
        name: name.to_owned(),
        license: "MIT".to_owned(),
    }
}

struct Work(PathBuf);

impl Work {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("karat-scaffold-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Work(dir)
    }

    /// The project `demo`, which has no app yet.
    fn project(&self) -> PathBuf {
        let dir = self.0.join("demo");
        let files = project_files(&new_args("demo", Some(REV)), "0.0.0").unwrap();
        write_tree(&dir, &files).unwrap();
        dir
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// Names of the files and directories in `dir`, sorted.
fn names(dir: impl AsRef<Path>) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn app_names() {
    for (input, name) in [
        ("my_app", "my_app"),
        (" My App ", "my_app"),
        ("My-App", "my_app"),
        ("crm2", "crm2"),
        ("a_2", "a_2"),
    ] {
        assert_eq!(app_name(input).unwrap(), name, "{input:?}");
    }
    let long = "a".repeat(51);
    for input in [
        "",
        " ",
        "2app",
        "_app",
        "app_",
        "a__b",
        "a/b",
        "../app",
        "a.b",
        "aplikasi\u{e9}",
        "a\nb",
        &long,
        // Rust, Karat, and built-in apps.
        "match",
        "gen",
        "std",
        "test",
        "karat",
        "frappe",
        "karat_fixtures", //
        // Built-in Frappe modules: a `Module Def` can belong to only one app.
        "core",
        "Desk",
        "custom",
    ] {
        let e = app_name(input).unwrap_err();
        assert_eq!(e.exit_code(), 2, "{input:?}");
        assert!(e.to_string().contains(&format!("{input:?}")), "{e}");
    }
    assert!(app_name(&"a".repeat(50)).is_ok());
}

/// Module name = app title, and `scrub(module)` = its directory name (app composition condition).
#[test]
fn app_title_cases() {
    for (name, expected) in [("my_app", "My App"), ("crm2", "Crm2"), ("a_2", "A 2")] {
        assert_eq!(title(name), expected);
        assert_eq!(scrub(expected), name);
    }
}

#[test]
fn project_names() {
    for name in ["demo", "Demo-2", "my_site"] {
        assert!(project_files(&new_args(name, Some(REV)), "0.0.0").is_ok());
    }
    for name in [
        "", "2demo", "-x", "a b", "a/b", "..", "/tmp/x", "a\"b", "karat",
    ] {
        let e = project_files(&new_args(name, Some(REV)), "0.0.0").unwrap_err();
        assert_eq!(e.exit_code(), 2, "{name:?}");
    }
}

/// Karat source: the given commit, or the release tag of this binary. Version 0.0.0 has no tag yet.
#[test]
fn karat_source_cases() {
    let manifest = |args: &NewArgs, version: &str| {
        let files = project_files(args, version).unwrap();
        files
            .into_iter()
            .find(|(p, _)| p == "Cargo.toml")
            .unwrap()
            .1
    };
    let source = |tail: &str| {
        format!("karat-upstream = {{ git = \"https://github.com/xhijack/karat\", {tail} }}\n")
    };
    assert!(manifest(&new_args("demo", None), "1.2.3").contains(&source("tag = \"v1.2.3\"")));
    let rev = source(&format!("rev = \"{REV}\""));
    for version in ["0.0.0", "1.2.3"] {
        assert!(manifest(&new_args("demo", Some(REV)), version).contains(&rev));
    }

    let e = project_files(&new_args("demo", None), "0.0.0").unwrap_err();
    assert_eq!(e.exit_code(), 2);
    let command = "karat new demo --karat-rev \"$(git ls-remote https://github.com/xhijack/karat HEAD | cut -f1)\"";
    assert!(e.to_string().contains(command), "{e}");
    let mut fork = new_args("demo", None);
    fork.karat_git = "https://example.com/karat".to_owned();
    let e = project_files(&fork, "0.0.0").unwrap_err().to_string();
    assert!(
        e.contains("karat new demo --karat-git https://example.com/karat --karat-rev"),
        "{e}"
    );

    for rev in ["", "main", "abc", "--x", &"a".repeat(41)] {
        let e = project_files(&new_args("demo", Some(rev)), "1.2.3").unwrap_err();
        assert_eq!(e.exit_code(), 2, "{rev:?}");
    }
}

/// Cargo parses `git = "..."` as a URL, so the scp form and local paths, which `git` accepts, are rejected.
#[test]
fn git_urls() {
    let files = |git: &str| {
        let mut args = new_args("demo", Some(REV));
        args.karat_git = git.to_owned();
        project_files(&args, "0.0.0")
    };
    for git in [
        "https://example.com/karat.git",
        "http://127.0.0.1:3000/karat",
        "ssh://git@example.com/org/karat.git",
        "git://example.com/karat",
        "file:///srv/karat.git",
    ] {
        assert!(files(git).is_ok(), "{git}");
    }
    for git in [
        "",
        "git@example.com:org/karat.git",
        "host:org/karat",
        "../karat",
        "/srv/karat",
        "example.com/karat",
        "ftp://example.com/karat",
        "https://",
        "https://example.com/a\nb",
    ] {
        let e = files(git).unwrap_err();
        assert_eq!(e.exit_code(), 2, "{git:?}");
        assert!(e.to_string().contains(&format!("{git:?}")), "{e}");
    }
}

#[test]
fn string_toml() {
    assert_eq!(
        toml_string("license", r#"a "b" \c"#).unwrap(),
        r#""a \"b\" \\c""#
    );
    for bad in ["", "a\nb", "a\u{7f}"] {
        assert_eq!(toml_string("license", bad).unwrap_err().exit_code(), 2);
    }
}

#[test]
fn all_placeholders_filled() {
    let project = project_files(&new_args("demo", Some(REV)), "0.0.0").unwrap();
    let app = app_files("my_app", "MIT").unwrap();
    for (path, text) in project.iter().chain(&app) {
        assert!(
            !path.contains("{{") && !text.contains("{{"),
            "{path}: {text}"
        );
        assert!(text.ends_with('\n'), "{path}");
    }
}

#[test]
fn line_insertion() {
    let text = "a\n    // karat:apps - x\n    b\n";
    let one = insert_line(text, "&satu::App,").unwrap();
    assert_eq!(one, "a\n    &satu::App,\n    // karat:apps - x\n    b\n");
    let two = insert_line(&one, "&dua::App,").unwrap();
    assert_eq!(
        two,
        "a\n    &satu::App,\n    &dua::App,\n    // karat:apps - x\n    b\n"
    );
    assert_eq!(insert_line("a\n", "x"), None);
}

#[test]
fn existing_directory_is_untouched() {
    let work = Work::new("ada");
    let files = vec![("a/b.txt".to_owned(), "x\n".to_owned())];
    let dir = work.0.join("baru");
    write_tree(&dir, &files).unwrap();
    assert_eq!(read(dir.join("a/b.txt")), "x\n");

    // Also an empty directory and a broken symlink.
    let empty = work.0.join("kosong");
    std::fs::create_dir(&empty).unwrap();
    let link = work.0.join("tautan");
    symlink(work.0.join("tidak-ada"), &link).unwrap();
    for dir in [&dir, &empty, &link] {
        let e = write_tree(dir, &[("lain".to_owned(), String::new())]).unwrap_err();
        assert_eq!(e.exit_code(), 2);
        assert!(e.to_string().contains("already exists"), "{e}");
    }
    assert_eq!(std::fs::read_dir(&empty).unwrap().count(), 0);
    assert!(!dir.join("lain").exists() && !work.0.join("tidak-ada").exists());
}

#[test]
fn failure_midway_removes_new_directory() {
    let work = Work::new("tengah");
    let dir = work.0.join("baru");
    // `a` is a file, so `a/b` cannot be written.
    let files = [
        ("a".to_owned(), String::new()),
        ("a/b".to_owned(), String::new()),
    ];
    assert!(matches!(write_tree(&dir, &files), Err(CliError::Io { .. })));
    assert!(!dir.exists());
}

#[test]
fn app_is_added() {
    let work = Work::new("app");
    let dir = work.project();
    assert_eq!(add_app(&dir, &app_args("My App")).unwrap(), "my_app");
    assert_eq!(add_app(&dir, &app_args("crm2")).unwrap(), "crm2");
    let main = read(dir.join("src/main.rs"));
    assert!(
        main.contains("        &my_app::App,\n        &crm2::App,\n        // karat:apps"),
        "{main}"
    );
    let cargo = read(dir.join("Cargo.toml"));
    let deps = "my_app = { path = \"apps/my_app\" }\ncrm2 = { path = \"apps/crm2\" }\n# karat:apps";
    assert!(cargo.contains(deps), "{cargo}");
    assert_eq!(read(dir.join("apps/my_app/my_app/modules.txt")), "My App\n");
}

/// Every rejection leaves the project as it was.
#[test]
fn app_rejected_without_writes() {
    let work = Work::new("tolak");
    let dir = work.project();
    let state = || {
        (
            read(dir.join("Cargo.toml")),
            read(dir.join("src/main.rs")),
            dir.join("apps").exists(),
        )
    };
    let before = state();
    for name in ["match", "2x", "demo"] {
        let e = add_app(&dir, &app_args(name)).unwrap_err();
        assert_eq!(e.exit_code(), 2, "{name}");
        assert_eq!(state(), before, "{name}");
    }

    std::fs::create_dir(dir.join("sites/dua")).unwrap();
    let e = add_app(&dir, &app_args("dua")).unwrap_err();
    assert!(e.to_string().contains("site named dua"), "{e}");
    assert_eq!(state(), before);

    // Not a `karat new` project: there is no Cargo.toml, or its marker is gone.
    assert_eq!(
        add_app(&work.0, &app_args("satu")).unwrap_err().exit_code(),
        2
    );
    assert_eq!(std::fs::read_dir(&work.0).unwrap().count(), 1);
    for file in ["Cargo.toml", "src/main.rs"] {
        let text = read(dir.join(file));
        std::fs::write(dir.join(file), text.replace(MARKER, "")).unwrap();
        let e = add_app(&dir, &app_args("satu")).unwrap_err();
        assert!(e.to_string().contains(file), "{e}");
        std::fs::write(dir.join(file), text).unwrap();
        assert_eq!(state(), before, "{file}");
    }

    // An app that already exists, also if its directory was deleted but its registration was not.
    add_app(&dir, &app_args("satu")).unwrap();
    let before = state();
    assert_eq!(add_app(&dir, &app_args("satu")).unwrap_err().exit_code(), 2);
    std::fs::remove_dir_all(dir.join("apps/satu")).unwrap();
    assert_eq!(add_app(&dir, &app_args("satu")).unwrap_err().exit_code(), 2);
    assert_eq!(state(), before);
    assert!(!dir.join("apps/satu").exists());
}

/// What is not the business of `new-app` stays: the user's other files, symlinks, and permission modes.
#[test]
fn user_files_are_kept() {
    let work = Work::new("pengguna");
    let dir = work.project();
    let (cargo, main) = (dir.join("Cargo.toml"), dir.join("src/main.rs"));
    let drafts = [dir.join("Cargo.toml.new"), dir.join("src/main.rs.new")];
    for draft in &drafts {
        std::fs::write(draft, "draft\n").unwrap();
    }
    let shared = work.0.join("bersama.rs");
    std::fs::rename(&main, &shared).unwrap();
    symlink(&shared, &main).unwrap();
    for file in [&cargo, &shared] {
        std::fs::set_permissions(file, Permissions::from_mode(0o640)).unwrap();
    }

    add_app(&dir, &app_args("satu")).unwrap();
    for draft in &drafts {
        assert_eq!(read(draft), "draft\n");
    }
    assert!(std::fs::symlink_metadata(&main).unwrap().is_symlink());
    assert!(read(&shared).contains("&satu::App,"));
    assert!(read(&cargo).contains("satu = {"));
    for file in [&cargo, &shared] {
        let mode = std::fs::metadata(file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640, "{}", file.display());
    }
}

/// The new content of `Cargo.toml` cannot be prepared: `src/main.rs` is not touched yet, and the app directory is
/// dropped.
#[test]
fn failed_app_write_is_undone() {
    let work = Work::new("batal");
    let dir = work.project();
    let main = std::fs::File::options()
        .write(true)
        .open(dir.join("src/main.rs"))
        .unwrap();
    main.set_modified(SystemTime::UNIX_EPOCH).unwrap();
    // Another file already uses the name of the temporary file.
    let taken = dir.join(format!("Cargo.toml.karat-{}.tmp", std::process::id()));
    std::fs::write(&taken, "owned by the user\n").unwrap();

    let e = add_app(&dir, &app_args("satu")).unwrap_err();
    assert!(matches!(e, CliError::Io { .. }), "{e}");
    assert_eq!(read(taken), "owned by the user\n");
    let main = std::fs::metadata(dir.join("src/main.rs")).unwrap();
    assert_eq!(main.modified().unwrap(), SystemTime::UNIX_EPOCH);
    assert_eq!(names(dir.join("src")), ["main.rs"]);
    assert!(!dir.join("apps/satu").exists());
}

/// Replacing `Cargo.toml` fails after `src/main.rs`: `src/main.rs` is restored, and the app directory is dropped.
#[test]
fn failed_app_registration_is_reverted() {
    let work = Work::new("kembali");
    let dir = work.project();
    let app = dir.join("apps/satu");
    std::fs::create_dir_all(&app).unwrap();
    let before = (names(&dir), read(dir.join("src/main.rs")));
    let main = Edit::new(dir.join("src/main.rs"), "&satu::App,".to_owned()).unwrap();
    // A file cannot be `rename`d over a directory.
    let cargo = Edit {
        path: dir.join("sites"),
        line: String::new(),
        old: String::new(),
        new: "x\n".to_owned(),
    };

    let e = register(&main, &cargo, &app).unwrap_err();
    assert!(matches!(e, CliError::Io { .. }), "{e}");
    assert_eq!((names(&dir), read(dir.join("src/main.rs"))), before);
    assert_eq!(names(dir.join("src")), ["main.rs"]);
    assert!(!app.exists());
}

#[test]
fn failed_revert_names_the_lines() {
    let main = Edit {
        path: "/tidak-ada/main.rs".into(),
        line: "&satu::App,".to_owned(),
        old: String::new(),
        new: String::new(),
    };
    let e = main.restore(CliError::Db("first cause".to_owned()));
    for part in ["first cause", "/tidak-ada/main.rs", "`&satu::App,`"] {
        assert!(e.to_string().contains(part), "{e}");
    }
}

/// Two concurrent `new-app`s: the second is rejected without writing, and no registration is lost.
#[test]
fn concurrent_apps() {
    let work = Work::new("serentak");
    let dir = work.project();
    let other = std::fs::File::open(&dir).unwrap();
    other.try_lock().unwrap();
    let e = add_app(&dir, &app_args("satu")).unwrap_err();
    assert_eq!(e.exit_code(), 2);
    assert!(e.to_string().contains(BUSY), "{e}");
    assert!(!dir.join("apps").exists());
    other.unlock().unwrap();

    let apps = ["a", "b", "c", "d", "e", "f"];
    std::thread::scope(|scope| {
        for name in apps {
            let dir = &dir;
            scope.spawn(move || {
                while let Err(e) = add_app(dir, &app_args(name)) {
                    assert!(e.to_string().contains(BUSY), "{name}: {e}");
                    std::thread::yield_now();
                }
            });
        }
    });
    let (cargo, main) = (read(dir.join("Cargo.toml")), read(dir.join("src/main.rs")));
    for name in apps {
        assert!(cargo.contains(&format!("\n{name} = {{ path")), "{cargo}");
        assert!(main.contains(&format!("&{name}::App,")), "{main}");
    }
}
