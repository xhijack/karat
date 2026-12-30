//! `karat new <name>` and `karat new-app <name>` (M6 S20): a Cargo project with Karat, and a Rust app inside it. Karat
//! does not load plugins at run time, so apps are compiled together with the project binary (M6-D16).
//!
//! All input is checked before the first file is written, and an existing directory is not touched. The differences
//! from `bench new-app`: DEV-90.
//!
//! The files are in `templates/`. The manifests there are named `Cargo.toml.in` because `cargo vendor` drops
//! directories that contain a `Cargo.toml`. `Cargo.lock` and `rust-toolchain.toml` there are symlinks to the files of
//! this repo: a new project uses the dependency versions and toolchain that are tested here.

use crate::CliError;
use karat_sdk::hooks::KNOWN_APPS;
use karat_sdk::report::scrub;
use serde_json::Value as Json;
use std::fs::TryLockError;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

const REPOSITORY: &str = "https://github.com/xhijack/karat";

/// The project line above which `karat new-app` inserts an app.
const MARKER: &str = "karat:apps";

const BUSY: &str = "another `karat new-app` is running in this project";

/// Crate names that an app cannot use: Rust keywords, Rust's built-in crates, and the `karat` facade.
const RESERVED: &str = "\
    abstract alloc as async await become box break const continue core crate do dyn else enum extern false final fn \
    for gen if impl in karat let loop macro match mod move mut override priv proc_macro pub ref return self static \
    std struct super test trait true try type typeof unsafe unsized use virtual where while yield";

#[derive(clap::Args, Debug)]
pub struct NewArgs {
    /// Project name; also the name of the directory to create.
    pub name: String,
    /// Karat Git repo that the project uses.
    #[arg(long, value_name = "URL", default_value = REPOSITORY)]
    pub karat_git: String,
    /// Karat commit that the project uses (default: the release tag of this binary version).
    #[arg(long, value_name = "COMMIT")]
    pub karat_rev: Option<String>,
}

#[derive(clap::Args, Debug)]
pub struct NewAppArgs {
    /// App name, for example `my_app`.
    pub name: String,
    /// License of the app in its `Cargo.toml`.
    #[arg(long, default_value = "MIT")]
    pub license: String,
}

/// `(relative path, content)`.
type File = (String, String);

/// `karat new`: creates the directory `<name>` in the working directory.
pub fn new(args: &NewArgs) -> Result<(), CliError> {
    let files = project_files(args, env!("CARGO_PKG_VERSION"))?;
    let name = &args.name;
    write_tree(Path::new(name), &files)?;
    println!(
        "Project {name} created. Next steps, see {name}/README.md for the Desk bundle:\n\n  \
         cd {name}\n  export KARAT_DESK_BUNDLE=<Desk bundle directory>\n  cargo build --release"
    );
    Ok(())
}

/// `karat new-app`: adds an app to the project in the working directory.
pub fn new_app(args: &NewAppArgs) -> Result<(), CliError> {
    let name = add_app(Path::new("."), args)?;
    println!(
        "App {name} written to apps/{name} and registered in Cargo.toml and src/main.rs. Next steps:\n\n  \
         cargo build --release\n  target/release/karat --site <site> install-app {name}"
    );
    Ok(())
}

fn refuse<T>(message: String) -> Result<T, CliError> {
    Err(CliError::CommandFailed(message))
}

/// Project files. `version` = the version of this binary.
fn project_files(args: &NewArgs, version: &str) -> Result<Vec<File>, CliError> {
    let (name, git) = (args.name.as_str(), args.karat_git.as_str());
    let ok = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && name != "karat";
    if !ok {
        return refuse(format!(
            "Project name {name:?} is invalid: a letter first, then letters, digits, `-`, or `_`, and not `karat`"
        ));
    }
    // Cargo parses this address as a URL; `git` also accepts a path and the form `user@host:path`.
    let url = matches!(
        git.split_once("://"),
        Some(("https" | "http" | "ssh" | "git" | "file", rest)) if !rest.is_empty()
    );
    if !url {
        return refuse(format!(
            "--karat-git {git:?} is not an https, http, ssh, git, or file URL, for example \
             ssh://git@github.com/org/karat.git or file:///home/user/karat"
        ));
    }
    let source = toml_string("karat-git", git)?;
    let (kind, reference) = match &args.karat_rev {
        Some(rev)
            if (7..=40).contains(&rev.len()) && rev.chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            ("rev", rev.clone())
        }
        Some(rev) => {
            return refuse(format!(
                "--karat-rev {rev:?} is not a commit hash (7 to 40 hexadecimal digits)"
            ));
        }
        None if version == "0.0.0" => {
            let from = if git == REPOSITORY {
                String::new()
            } else {
                format!(" --karat-git {git}")
            };
            return refuse(format!(
                "This Karat is not released yet (version {version}), so the commit that the project uses must be given. For the \
                 latest commit:\n\n  karat new {name}{from} --karat-rev \"$(git ls-remote {git} HEAD | cut -f1)\""
            ));
        }
        None => ("tag", format!("v{version}")),
    };
    let source = format!("git = {source}, {kind} = \"{reference}\"");
    let fill = |text: &str| {
        render(
            text,
            &[
                ("name", name),
                ("karat_source", &source),
                ("karat_git", git),
                ("karat_ref", &reference),
                ("frappe_tag", karat_upstream::upstream_tag()),
            ],
        )
    };
    Ok([
        (
            "Cargo.toml",
            include_str!("../../templates/new/Cargo.toml.in"),
        ),
        ("Cargo.lock", include_str!("../../templates/new/Cargo.lock")),
        (
            "rust-toolchain.toml",
            include_str!("../../templates/new/rust-toolchain.toml"),
        ),
        ("src/main.rs", include_str!("../../templates/new/main.rs")),
        (
            "sites/common_site_config.json",
            include_str!("../../templates/new/common_site_config.json"),
        ),
        (".gitignore", include_str!("../../templates/new/gitignore")),
        ("README.md", include_str!("../../templates/new/README.md")),
    ]
    .map(|(path, text)| (path.to_owned(), fill(text)))
    .into())
}

/// Writes the app `args.name` to `project` and registers it; the result is the app name. The directory `project` is
/// locked meanwhile, because the registrations of two concurrent `new-app`s would overwrite each other.
fn add_app(project: &Path, args: &NewAppArgs) -> Result<String, CliError> {
    let lock = std::fs::File::open(project).map_err(io(project))?;
    // Any other error means that the file system does not know locks (NFS); the app is still added, without a lock.
    if let Err(TryLockError::WouldBlock) = lock.try_lock() {
        return refuse(format!("{BUSY}. Try again after it finishes"));
    }
    let added = add_app_locked(project, args);
    let _ = lock.unlock();
    added
}

fn add_app_locked(project: &Path, args: &NewAppArgs) -> Result<String, CliError> {
    let name = app_name(&args.name)?;
    let files = app_files(&name, &args.license)?;
    let main = Edit::new(project.join("src/main.rs"), format!("&{name}::App,"))?;
    let cargo = Edit::new(
        project.join("Cargo.toml"),
        format!("{name} = {{ path = \"apps/{name}\" }}"),
    )?;
    if cargo.old.lines().any(|l| l == format!("name = \"{name}\"")) {
        return refuse(format!("App name {name:?} is already used by this project"));
    }
    let mut dependencies = cargo
        .old
        .split("\n[")
        .filter(|section| section.contains(MARKER))
        .flat_map(str::lines)
        .filter_map(|l| l.split(['=', '.']).next());
    if dependencies.any(|key| key.trim() == name) {
        return refuse(format!("{name} already exists in {}", cargo.path.display()));
    }
    // `frappe/commands/utils.py:make_app`.
    if project.join("sites").join(&name).exists() {
        return refuse(format!(
            "This project has a site named {name}; choose another name for the app"
        ));
    }

    let apps = project.join("apps");
    std::fs::create_dir_all(&apps).map_err(io(&apps))?;
    let app = apps.join(&name);
    write_tree(&app, &files)?;
    register(&main, &cargo, &app)?;
    Ok(name)
}

/// Installs both edits. On failure the app directory made by `write_tree` is dropped and both files get their old
/// content back.
fn register(main: &Edit, cargo: &Edit, app: &Path) -> Result<(), CliError> {
    let discard = |e: CliError| {
        let _ = std::fs::remove_dir_all(app);
        e
    };
    // A full disk fails here, before the user's files change.
    let new_main = main.stage(&main.new).map_err(discard)?;
    let new_cargo = cargo.stage(&cargo.new).map_err(discard)?;
    new_main.install().map_err(discard)?;
    // `discard` first: `restore` needs disk space.
    new_cargo.install().map_err(|e| main.restore(discard(e)))
}

/// `frappe.scrub(app_name)`. That name is also the Rust crate name, the module, and part of the name of the sample
/// DocType.
fn app_name(input: &str) -> Result<String, CliError> {
    let name = scrub(input.trim());
    let ok = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.split('_').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
        // `<Title> Note` must fit in a DocType name (61 characters).
        && name.len() <= 50;
    if !ok {
        return refuse(format!(
            "App name {input:?} is invalid: a letter first, then letters, digits, and single `_` between them, at most \
             50 characters"
        ));
    }
    let modules = karat_upstream::frappe_app()
        .read("modules.txt")
        .unwrap_or_default();
    let taken = KNOWN_APPS.contains(&name.as_str())
        || RESERVED.split(' ').any(|word| word == name)
        || String::from_utf8_lossy(&modules)
            .lines()
            .any(|module| scrub(module) == name);
    if taken {
        return refuse(format!(
            "App name {input:?} cannot be used: already used by Rust, Karat, or a Frappe module"
        ));
    }
    Ok(name)
}

/// `my_app` -> `My App`; `name` comes from [`app_name`], so no word is empty.
fn title(name: &str) -> String {
    let word = |word: &str| {
        let (first, rest) = word.split_at(1);
        first.to_ascii_uppercase() + rest
    };
    name.split('_').map(word).collect::<Vec<_>>().join(" ")
}

fn app_files(name: &str, license: &str) -> Result<Vec<File>, CliError> {
    let (title, license) = (title(name), toml_string("license", license)?);
    let fill = |text: &str| {
        render(
            text,
            &[("name", name), ("title", &title), ("license", &license)],
        )
    };
    Ok([
        (
            "Cargo.toml",
            include_str!("../../templates/new-app/Cargo.toml.in"),
        ),
        ("build.rs", include_str!("../../templates/new-app/build.rs")),
        ("src/lib.rs", include_str!("../../templates/new-app/lib.rs")),
        ("src/api.rs", include_str!("../../templates/new-app/api.rs")),
        ("{{name}}/modules.txt", "{{title}}\n"),
        (
            "{{name}}/patches.txt",
            include_str!("../../templates/new-app/patches.txt"),
        ),
        (
            "{{name}}/{{name}}/doctype/{{name}}_note/{{name}}_note.json",
            include_str!("../../templates/new-app/note.json"),
        ),
    ]
    .map(|(path, text)| (fill(path), fill(text)))
    .into())
}

fn render(text: &str, values: &[(&str, &str)]) -> String {
    values.iter().fold(text.to_owned(), |text, (key, value)| {
        text.replace(&format!("{{{{{key}}}}}"), value)
    })
}

/// `value` as a TOML string. JSON escapes are valid in TOML; control characters are rejected.
fn toml_string(option: &str, value: &str) -> Result<String, CliError> {
    if value.is_empty() || value.chars().any(char::is_control) {
        return refuse(format!("--{option} {value:?} is invalid"));
    }
    Ok(Json::from(value).to_string())
}

/// Writes `files` to `dir`, which must not exist yet. If it fails halfway, `dir` is dropped again.
fn write_tree(dir: &Path, files: &[File]) -> Result<(), CliError> {
    match std::fs::create_dir(dir) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            return refuse(format!(
                "{} already exists; nothing was written",
                dir.display()
            ));
        }
        created => created.map_err(io(dir))?,
    }
    for (path, text) in files {
        let path = dir.join(path);
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, text));
        if let Err(e) = written {
            let _ = std::fs::remove_dir_all(dir);
            return Err(io(&path)(e));
        }
    }
    Ok(())
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> CliError {
    let path = path.to_owned();
    move |source| CliError::Io { path, source }
}

/// One project file with one new line above [`MARKER`]; not written yet.
struct Edit {
    /// Without symlinks, so that a user's symlink is not replaced by a regular file.
    path: PathBuf,
    line: String,
    old: String,
    new: String,
}

impl Edit {
    fn new(path: PathBuf, line: String) -> Result<Self, CliError> {
        let old = match std::fs::read_to_string(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return refuse(format!(
                    "{} does not exist. Run `karat new-app` in a project directory made by `karat new`",
                    path.display()
                ));
            }
            read => read.map_err(io(&path))?,
        };
        let Some(new) = insert_line(&old, &line) else {
            return refuse(format!(
                "{} has no `{MARKER}` comment, where new apps are registered. Restore that comment from the \
                 `karat new` template",
                path.display()
            ));
        };
        let path = std::fs::canonicalize(&path).map_err(io(&path))?;
        Ok(Edit {
            path,
            line,
            old,
            new,
        })
    }

    /// Writes `text` to a temporary file next to the file, with the same mode. An existing file is not overwritten.
    fn stage(&self, text: &str) -> Result<Staged<'_>, CliError> {
        let mut temp = self.path.clone().into_os_string();
        temp.push(format!(".karat-{}.tmp", std::process::id()));
        let temp = PathBuf::from(temp);
        let mut file = std::fs::File::create_new(&temp).map_err(io(&temp))?;
        let staged = Staged {
            temp,
            path: &self.path,
        };
        std::fs::metadata(&self.path)
            .and_then(|m| file.set_permissions(m.permissions()))
            .and_then(|()| file.write_all(text.as_bytes()))
            .map_err(io(&staged.temp))?;
        Ok(staged)
    }

    /// Puts the old content back because of `cause`; the result is the error for the user.
    fn restore(&self, cause: CliError) -> CliError {
        match self.stage(&self.old).and_then(Staged::install) {
            Ok(()) => cause,
            Err(e) => CliError::CommandFailed(format!(
                "{cause}\nThe old content of {} cannot be restored ({e}). Delete the line `{}` from that file",
                self.path.display(),
                self.line
            )),
        }
    }
}

/// New content of one file in a temporary file, which is dropped if it does not get installed.
struct Staged<'a> {
    temp: PathBuf,
    path: &'a Path,
}

impl Staged<'_> {
    fn install(self) -> Result<(), CliError> {
        std::fs::rename(&self.temp, self.path).map_err(io(self.path))
    }
}

impl Drop for Staged<'_> {
    fn drop(&mut self) {
        // After a successful `install` the file no longer exists.
        let _ = std::fs::remove_file(&self.temp);
    }
}

/// `text` with `line` above the first [`MARKER`] line, with the same indentation.
fn insert_line(text: &str, line: &str) -> Option<String> {
    let marker = text.lines().find(|l| l.contains(MARKER))?;
    let indent = &marker[..marker.len() - marker.trim_start().len()];
    Some(text.replacen(marker, &format!("{indent}{line}\n{marker}"), 1))
}

#[cfg(test)]
mod tests;
