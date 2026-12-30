//! `karat version [-f plain|table|json|legacy]` (`frappe/commands/utils.py:get_version`, cli.md 2.3 and [C] 3.6,
//! D-CLI-5).
//!
//! Without a site. Apps = `sorted(frappe.get_all_apps())`: Karat uses [`AppFiles::apps`] (embedded apps and the source
//! directories of `--apps`; D-CLI-5) because Karat's sites directory has no bench `apps.txt`. `commit` = 7 characters
//! of the git HEAD of the app source and `branch` = `get_app_branch` (both `""` because the app source has no `.git`,
//! the same as the oracle container; registry row S-BOOT-19, like `branch` in boot), `version` = the `<branch>_version`
//! hook (never present) or `__version__`. The version of the Karat binary is `karat --version`.

use crate::{CliError, GlobalOpts};
use karat_core::AppFiles;

/// `--format/-f` (`click.Choice(["plain", "table", "json", "legacy"])`, default `plain`).
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VersionFormat {
    #[default]
    Plain,
    Table,
    Json,
    Legacy,
}

#[derive(clap::Args, Debug, Clone)]
pub struct VersionArgs {
    /// Output format.
    #[arg(short = 'f', long = "format", value_enum, default_value_t = VersionFormat::Plain)]
    pub format: VersionFormat,
}

/// One `app_info` row (key order = the upstream insertion order: `commit`, `app`, `branch`, `version`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppInfo {
    pub commit: String,
    pub app: String,
    pub branch: String,
    pub version: String,
}

/// The apps in `files` with their `__version__` ([`karat_sdk::app::app_version`]), sorted by name; an app without
/// `__version__` is skipped.
pub fn app_infos(files: &AppFiles) -> Vec<AppInfo> {
    let mut out = Vec::new();
    for app in files.apps() {
        let Some(version) = karat_sdk::app::app_version(files, &app) else {
            continue;
        };
        // STUB S-BOOT-19: `commit` (`git rev-parse --short HEAD`) and `branch` (`get_app_branch`) do not run
        // git; `""` equals the oracle because the app source (D-3) has no `.git`.
        out.push(AppInfo {
            commit: String::new(),
            app,
            branch: String::new(),
            version,
        });
    }
    out
}

/// The output text in format `format` (without a newline after the last line).
pub fn render(format: VersionFormat, data: &[AppInfo]) -> String {
    match format {
        VersionFormat::Legacy => data
            .iter()
            .map(|a| format!("{} {}", a.app, a.version))
            .collect::<Vec<_>>()
            .join("\n"),
        VersionFormat::Plain => data
            .iter()
            .map(|a| format!("{} {} {} ({})", a.app, a.version, a.branch, a.commit))
            .collect::<Vec<_>>()
            .join("\n"),
        VersionFormat::Table => {
            let mut rows = vec![[
                "App".to_owned(),
                "Version".to_owned(),
                "Branch".to_owned(),
                "Commit".to_owned(),
            ]];
            rows.extend(data.iter().map(|a| {
                [
                    a.app.clone(),
                    a.version.clone(),
                    a.branch.clone(),
                    a.commit.clone(),
                ]
            }));
            ascii_table(&rows)
        }
        VersionFormat::Json => {
            // `json.dumps(data, indent=4)`: separators `", "`/`": "` (indent removes the trailing space after the
            // comma), insertion order, `ensure_ascii`.
            if data.is_empty() {
                return "[]".to_owned();
            }
            let s = |v: &str| karat_core::json::py_json_dumps(&v.to_owned().into());
            let items: Vec<String> = data
                .iter()
                .map(|a| {
                    format!(
                        "    {{\n        \"commit\": {},\n        \"app\": {},\n        \"branch\": {},\n        \
                         \"version\": {}\n    }}",
                        s(&a.commit),
                        s(&a.app),
                        s(&a.branch),
                        s(&a.version)
                    )
                })
                .collect();
            format!("[\n{}\n]", items.join(",\n"))
        }
    }
}

/// `terminaltables.AsciiTable(data).table`: outer border, a line below the header, one space of padding, left-aligned.
fn ascii_table(rows: &[[String; 4]]) -> String {
    let mut widths = [0usize; 4];
    for r in rows {
        for (w, c) in widths.iter_mut().zip(r) {
            *w = (*w).max(c.chars().count());
        }
    }
    let border = format!(
        "+{}+",
        widths
            .iter()
            .map(|w| "-".repeat(w + 2))
            .collect::<Vec<_>>()
            .join("+")
    );
    let line = |r: &[String; 4]| {
        format!(
            "|{}|",
            r.iter()
                .zip(widths)
                .map(|(c, w)| format!(" {c:w$} "))
                .collect::<Vec<_>>()
                .join("|")
        )
    };
    let mut out = vec![border.clone()];
    for (i, r) in rows.iter().enumerate() {
        out.push(line(r));
        if i == 0 {
            out.push(border.clone());
        }
    }
    out.push(border);
    out.join("\n")
}

/// `karat version`.
pub fn version(opts: &GlobalOpts, args: &VersionArgs) -> Result<(), CliError> {
    let data = app_infos(&crate::app_config::app_files(opts));
    let text = render(args.format, &data);
    if !text.is_empty() {
        println!("{text}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn data() -> Vec<AppInfo> {
        ["frappe 16.63.1", "karat_fixtures 0.0.1"]
            .iter()
            .map(|s| {
                let (app, version) = s.split_once(' ').unwrap();
                AppInfo {
                    commit: String::new(),
                    app: app.into(),
                    branch: String::new(),
                    version: version.into(),
                }
            })
            .collect()
    }

    /// Golden [C] cli.md 3.6 (output of `bench version` in the oracle image container).
    #[test]
    fn golden_version_four_formats() {
        let d = data();
        assert_eq!(
            render(VersionFormat::Plain, &d),
            "frappe 16.63.1  ()\nkarat_fixtures 0.0.1  ()"
        );
        assert_eq!(
            render(VersionFormat::Legacy, &d),
            "frappe 16.63.1\nkarat_fixtures 0.0.1"
        );
        assert_eq!(
            render(VersionFormat::Json, &d),
            "[\n    {\n        \"commit\": \"\",\n        \"app\": \"frappe\",\n        \"branch\": \"\",\n        \
             \"version\": \"16.63.1\"\n    },\n    {\n        \"commit\": \"\",\n        \"app\": \"karat_fixtures\",\n        \
             \"branch\": \"\",\n        \"version\": \"0.0.1\"\n    }\n]"
        );
        assert_eq!(
            render(VersionFormat::Table, &d),
            "+----------------+---------+--------+--------+\n\
             | App            | Version | Branch | Commit |\n\
             +----------------+---------+--------+--------+\n\
             | frappe         | 16.63.1 |        |        |\n\
             | karat_fixtures | 0.0.1   |        |        |\n\
             +----------------+---------+--------+--------+"
        );
    }

    /// Apps are read from `<apps>/<app>/<app>/__init__.py`, sorted by name; directories without the module are skipped.
    #[test]
    fn app_from_source_directory() {
        let dir = std::env::temp_dir().join(format!("karat-s22-version-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (app, v) in [
            ("zeta", Some("1.0")),
            ("alpha", Some("2.0")),
            ("kosong", None),
        ] {
            std::fs::create_dir_all(dir.join(app).join(app)).unwrap();
            if let Some(v) = v {
                std::fs::write(
                    dir.join(app).join(app).join("__init__.py"),
                    format!("__version__ = \"{v}\"\n"),
                )
                .unwrap();
            }
        }
        let got = app_infos(&AppFiles::new(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
        let names: Vec<_> = got
            .iter()
            .map(|a| (a.app.as_str(), a.version.as_str()))
            .collect();
        assert_eq!(names, [("alpha", "2.0"), ("zeta", "1.0")]);
    }
}
