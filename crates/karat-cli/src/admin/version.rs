//! `karat version [-f plain|table|json|legacy]` (`frappe/commands/utils.py:get_version`, cli.md 2.3 dan [C] 3.6,
//! D-CLI-5).
//!
//! Tanpa site. App = `sorted(frappe.get_all_apps())`: Karat membaca app dari direktori source `--apps` (`var/apps`,
//! setiap `<app>/<app>/__init__.py`; D-CLI-5) karena direktori sites Karat tidak memuat `apps.txt` bench. `commit` =
//! 7 karakter HEAD git source app dan `branch` = `get_app_branch` (keduanya `""` karena source app tanpa `.git`, sama
//! dengan container oracle; baris registri S-BOOT-19, seperti `branch` di boot), `version` = `<branch>_version`
//! hooks (tidak pernah ada) atau `__version__`. Versi binary Karat lewat `karat --version`.

use crate::{CliError, GlobalOpts};
use std::path::Path;

/// `--format/-f` (`click.Choice(["plain", "table", "json", "legacy"])`, bawaan `plain`).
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
    /// Format keluaran.
    #[arg(short = 'f', long = "format", value_enum, default_value_t = VersionFormat::Plain)]
    pub format: VersionFormat,
}

/// Satu baris `app_info` (urutan kunci = urutan sisip upstream: `commit`, `app`, `branch`, `version`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppInfo {
    pub commit: String,
    pub app: String,
    pub branch: String,
    pub version: String,
}

/// App terpasang di `apps` beserta `__version__`-nya, urut nama.
pub fn app_infos(apps: &Path) -> Result<Vec<AppInfo>, CliError> {
    let entries = std::fs::read_dir(apps).map_err(|source| CliError::Io {
        path: apps.to_owned(),
        source,
    })?;
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| CliError::Io {
            path: apps.to_owned(),
            source,
        })?;
        let app = entry.file_name().to_string_lossy().into_owned();
        let init = entry.path().join(&app).join("__init__.py");
        let Ok(text) = std::fs::read_to_string(&init) else {
            continue;
        };
        let Some(version) = karat_desk::boot::versions::parse_version(&text) else {
            continue;
        };
        // STUB S-BOOT-19: `commit` (`git rev-parse --short HEAD`) dan `branch` (`get_app_branch`) tidak menjalankan
        // git; `""` sama dengan oracle karena source app (D-3) tanpa `.git`.
        out.push(AppInfo {
            commit: String::new(),
            app,
            branch: String::new(),
            version,
        });
    }
    out.sort_by(|a, b| a.app.cmp(&b.app));
    Ok(out)
}

/// Teks keluaran format `format` (tanpa newline akhir baris terakhir).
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
            // `json.dumps(data, indent=4)`: separator `", "`/`": "` (indent menghapus spasi akhir koma), urutan
            // sisip, `ensure_ascii`.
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

/// `terminaltables.AsciiTable(data).table`: border luar, garis di bawah judul, padding satu spasi, rata kiri.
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
    let data = app_infos(&opts.apps)?;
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

    /// Golden [C] cli.md 3.6 (keluaran `bench version` di container image oracle).
    #[test]
    fn golden_version_empat_format() {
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

    /// App dibaca dari `<apps>/<app>/<app>/__init__.py`, urut nama; direktori tanpa modul dilewati.
    #[test]
    fn app_dari_direktori_source() {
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
        let got = app_infos(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let names: Vec<_> = got
            .iter()
            .map(|a| (a.app.as_str(), a.version.as_str()))
            .collect();
        assert_eq!(names, [("alpha", "2.0"), ("zeta", "1.0")]);
    }
}
