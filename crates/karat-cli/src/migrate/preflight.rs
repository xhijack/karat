//! Rejections before any change to the site (docs/m6/migrate.md 5.3; SPEC.md:71). Upstream has no equivalent, since it
//! can run the Python patches of any app in the bench. Other migrate steps that are certain to be answered with D-4 are
//! rejected here too (ADR 0003 rule), because patches and every DocType file are committed at once.

use super::MigrateError;
use super::after_migrate::check_website_theme;
use super::orphans::{Apps, check_deletable, missing_documents};
use super::patches::{self, AppPatches};
use crate::install::precheck::{Migration, check_updates};
use karat_core::patch::{PatchDef, PatchPhase, parse_patches_txt};
use karat_core::{AppFiles, AppSource, Ctx, FrappeError, FrappeResult};
use karat_sdk::app::{AppSet, apps as rust_apps};
use karat_sdk::hooks::KNOWN_APPS;

/// Checks the site's apps and patches, then returns the patches of every installed app.
pub async fn check(
    ctx: &mut Ctx,
    files: &AppFiles,
    skip_fixtures: bool,
) -> Result<Vec<AppPatches>, MigrateError> {
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db)
        .await
        .map_err(FrappeError::from)?;
    if !installed.iter().any(|app| app == "frappe") {
        return Err(MigrateError::NoInstalledApps);
    }
    // STUB S-CLI-03: an app without its source or hook manifest cannot be migrated; going on would delete the jobs
    // and DocTypes of that app (`clear_events`, `remove_orphan_doctypes`).
    let missing = missing_apps(files, rust_apps(), &installed);
    if !missing.is_empty() {
        return Err(MigrateError::MissingApps(missing));
    }
    check_sources(files, rust_apps(), &installed)?;
    let apps = patches::collect(files, rust_apps(), &installed)?;
    let recorded = patches::recorded(ctx).await?;
    let mut runs_patches = false;
    for app in &apps {
        let mut pending = Vec::new();
        for patch in &app.patches {
            if recorded.contains(&patches::log_name(&patch.line))
                || patches::is_executed(ctx, &patch.line).await?
            {
                continue;
            }
            if patch.run.is_some() {
                runs_patches = true;
            } else {
                pending.push(patch.line.clone());
            }
        }
        // STUB S-CLI-02: a Python patch that is not recorded yet.
        if let Some(first) = pending.first() {
            return Err(MigrateError::PythonPatches {
                app: app.app.clone(),
                count: pending.len(),
                first: first.clone(),
            });
        }
    }
    let migration = Migration {
        installed: &installed,
        skip_fixtures,
        patches: runs_patches,
    };
    // Guards that migrate silences are silent here too.
    let site = ctx.site.clone();
    ctx.flags.in_migrate = true;
    if runs_patches {
        patches::disable_developer_mode(ctx);
    }
    let steps = check_steps(ctx, files, &migration).await;
    ctx.flags.in_migrate = false;
    ctx.site = site;
    steps?;
    Ok(apps)
}

async fn check_steps(
    ctx: &mut Ctx,
    files: &AppFiles,
    migration: &Migration<'_>,
) -> FrappeResult<()> {
    check_updates(ctx, migration).await?;
    let apps = Apps {
        files,
        installed: migration.installed,
    };
    check_deletable(ctx, apps).await?;
    check_website_theme(ctx).await
}

/// K-M6-26: `<--apps>/<app>/<app>/` wins over the embedded package just by existing, so an empty directory or an old
/// checkout makes the documents of that app look like orphans. Upstream fails earlier (`<app>.hooks` cannot be
/// imported), or its code and files are equally old.
fn check_sources(
    files: &AppFiles,
    rust: &AppSet,
    installed: &[String],
) -> Result<(), MigrateError> {
    for app in installed {
        if !matches!(files.source(app), Some(AppSource::Dir(_))) {
            continue;
        }
        let mut missing = Vec::new();
        if !files.exists(app, "modules.txt") {
            missing.push("modules.txt".to_owned());
        }
        let pack = match app.as_str() {
            "frappe" => Some(karat_upstream::frappe_app()),
            app => rust.get(app).map(|def| def.files),
        };
        if let Some(pack) = pack {
            // There is no directory below a file, so the package is what gets read.
            let embedded = AppFiles::layered("/dev/null", vec![(app.clone(), pack)]);
            missing.extend(missing_documents(files, &embedded, app)?);
        }
        if !missing.is_empty() {
            let app = app.clone();
            return Err(MigrateError::IncompleteSource { app, missing });
        }
        if let Some(def) = rust.get(app) {
            check_patches(files, app, &def.patches)?;
        }
    }
    Ok(())
}

/// K-M6-45 b: the patches that run are those in the binary, so a different `patches.txt` in `--apps` means the
/// documents of that app are from another release too. Without this its new patches would never be mentioned.
fn check_patches(files: &AppFiles, app: &str, binary: &[PatchDef]) -> Result<(), MigrateError> {
    let text = files.read_to_string(app, "patches.txt")?;
    let on_disk = parse_patches_txt(text.as_deref().unwrap_or_default()).map_err(|source| {
        MigrateError::PatchesTxt {
            app: app.to_owned(),
            source,
        }
    })?;
    for phase in [PatchPhase::PreModelSync, PatchPhase::PostModelSync] {
        let on_disk: Vec<&str> = on_disk
            .iter()
            .filter(|p| p.phase == phase)
            .map(|p| p.line.as_str())
            .collect();
        let binary: Vec<&str> = binary
            .iter()
            .filter(|p| p.phase == phase)
            .map(|p| p.name)
            .collect();
        if on_disk != binary {
            let only_in = |a: &[&str], b: &[&str]| -> Vec<String> {
                a.iter()
                    .filter(|line| !b.contains(line))
                    .map(|line| (*line).to_owned())
                    .collect()
            };
            return Err(MigrateError::PatchesMismatch {
                app: app.to_owned(),
                missing: only_in(&binary, &on_disk),
                extra: only_in(&on_disk, &binary),
            });
        }
    }
    Ok(())
}

/// Installed apps that are not compiled into the binary and are not data-only apps whose source exists.
fn missing_apps(files: &AppFiles, rust: &AppSet, installed: &[String]) -> Vec<String> {
    installed
        .iter()
        .filter(|app| {
            rust.get(app).is_none()
                && !(KNOWN_APPS.contains(&app.as_str()) && files.source(app).is_some())
        })
        .cloned()
        .collect()
}

/// Second layer for [`check`]: the patch runner never skips a Python patch silently.
pub(super) fn python_patch(ctx: &mut Ctx, line: &str) -> FrappeError {
    // STUB S-CLI-02
    ctx.not_implemented(format!("patch Python {line} (S-CLI-02)"))
}

/// A usable `installed_apps` of the site. A DB that does not record frappe must not be read as up to date
/// (`migrate/status.rs`) or as a site without hooks (`serve_versions.rs`).
pub(crate) fn parse_installed(raw: Option<&str>) -> FrappeResult<Vec<String>> {
    let apps = karat_db::globals::parse_installed_apps(raw).map_err(FrappeError::internal)?;
    if apps.iter().any(|app| app == "frappe") {
        Ok(apps)
    } else {
        Err(FrappeError::internal(
            "installed_apps is empty or does not contain frappe",
        ))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_sdk::app::{AppCallables, AppDef};
    use karat_sdk::report::ReportRegistry;
    use karat_upstream::Pack;

    #[test]
    fn app_without_source_or_manifest_rejected() {
        let root = std::env::temp_dir().join(format!("karat-preflight-{}", std::process::id()));
        for app in ["karat_fixtures", "erpnext"] {
            std::fs::create_dir_all(root.join(app).join(app)).unwrap();
        }
        let packs = vec![("frappe".to_owned(), karat_upstream::frappe_app())];
        let files = AppFiles::layered(&root, packs.clone());
        let none = AppSet::default();
        let apps = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        assert!(missing_apps(&files, &none, &apps(&["frappe", "karat_fixtures"])).is_empty());
        // The source exists, but its hooks cannot be read.
        assert_eq!(
            missing_apps(&files, &none, &apps(&["frappe", "erpnext", "lms"])),
            ["erpnext", "lms"]
        );
        let empty = AppFiles::layered("/tidak/ada", packs);
        assert_eq!(
            missing_apps(&empty, &none, &apps(&["frappe", "karat_fixtures"])),
            ["karat_fixtures"]
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// An empty directory, a checkout that lacks documents of the package, and an app without a package that has lost
    /// its `modules.txt`.
    #[test]
    fn source_on_disk_must_contain_pack_content() {
        let root = std::env::temp_dir().join(format!("karat-sumber-{}", std::process::id()));
        let frappe = root.join("frappe/frappe");
        std::fs::create_dir_all(&frappe).unwrap();
        std::fs::create_dir_all(root.join("karat_fixtures/karat_fixtures")).unwrap();
        let check = |root: &std::path::Path, app: &str| {
            let packs = vec![("frappe".to_owned(), karat_upstream::frappe_app())];
            let files = AppFiles::layered(root, packs);
            match check_sources(&files, &AppSet::default(), &[app.to_owned()]) {
                Ok(()) => Vec::new(),
                Err(MigrateError::IncompleteSource {
                    app: found,
                    missing,
                }) => {
                    assert_eq!(found, app);
                    missing
                }
                Err(e) => panic!("{e}"),
            }
        };
        assert!(check(std::path::Path::new("/tidak/ada"), "frappe").is_empty());
        assert_eq!(check(&root, "karat_fixtures"), ["modules.txt"]);

        // All standard documents of the package except one DocType and one Report.
        let empty = check(&root, "frappe");
        for name in [
            "modules.txt",
            "DocType ToDo",
            "Report ToDo",
            "Workspace Flow",
        ] {
            assert!(empty.iter().any(|m| m == name), "{name}: {empty:?}");
        }
        let pack = karat_upstream::frappe_app();
        for path in pack.entries().iter().map(|e| e.path) {
            let do_copy = path == "modules.txt" || path.ends_with(".json");
            if !do_copy || path.starts_with("desk/doctype/todo/") || path.contains("/report/todo/")
            {
                continue;
            }
            let to = frappe.join(path);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::write(to, pack.read(path).unwrap()).unwrap();
        }
        assert_eq!(check(&root, "frappe"), ["DocType ToDo", "Report ToDo"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The `patches.txt` in `--apps` must equal the binary: a missing line, a new line, a changed phase, and the order.
    #[test]
    fn patches_txt_on_disk_must_match_binary() {
        let root = std::env::temp_dir().join(format!("karat-patches-{}", std::process::id()));
        let dir = root.join("uji/uji");
        std::fs::create_dir_all(&dir).unwrap();
        let def = |name, phase| PatchDef {
            name,
            phase,
            doc: "",
            run: |_| Box::pin(async { Ok(()) }),
        };
        let binary = |patches| {
            static FILES: Pack = Pack::from_parts(&[], &[], &[], &[]);
            let mut set = AppSet::default();
            set.insert(AppDef {
                name: "uji",
                title: "Uji",
                version: "1.0.0",
                files: &FILES,
                hooks: serde_json::json!({}),
                patches,
                dashboards: Vec::new(),
                form_grid_templates: Vec::new(),
                callables: AppCallables::default(),
                reports: ReportRegistry::default(),
            })
            .unwrap();
            set
        };
        let rust = binary(vec![
            def("uji.a", PatchPhase::PreModelSync),
            def("uji.b", PatchPhase::PreModelSync),
            def("uji.c", PatchPhase::PostModelSync),
        ]);
        std::fs::write(dir.join("modules.txt"), "").unwrap();
        let (files, fixture) = (AppFiles::layered(&root, Vec::new()), ["uji".to_owned()]);
        let check = |text: &str| {
            std::fs::write(dir.join("patches.txt"), text).unwrap();
            match check_sources(&files, &rust, &fixture) {
                Ok(()) => None,
                Err(MigrateError::PatchesMismatch {
                    app,
                    missing,
                    extra,
                }) => {
                    assert_eq!(app, "uji");
                    Some((missing.join(" "), extra.join(" ")))
                }
                Err(e) => panic!("{e}"),
            }
        };
        let diff = |missing: &str, extra: &str| Some((missing.to_owned(), extra.to_owned()));
        let same = "[pre_model_sync]\nuji.a\n# catatan\nuji.b\n[post_model_sync]\nuji.c\n";
        assert_eq!(check(same), None);
        assert_eq!(
            check(&format!("{same}uji.d\n")),
            diff("", "uji.d"),
            "a patch that is not in the binary yet"
        );
        assert_eq!(
            check("[pre_model_sync]\nuji.a\n[post_model_sync]\nuji.c\n"),
            diff("uji.b", "")
        );
        assert_eq!(
            check("[pre_model_sync]\nuji.a\n[post_model_sync]\nuji.b\nuji.c\n"),
            diff("uji.b", "")
        );
        assert_eq!(
            check("[pre_model_sync]\nuji.b\nuji.a\n[post_model_sync]\nuji.c\n"),
            diff("", "")
        );
        std::fs::remove_file(dir.join("patches.txt")).unwrap();
        assert!(check_sources(&files, &rust, &fixture).is_err());
        assert!(check_sources(&files, &binary(Vec::new()), &fixture).is_ok());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn corrupt_installed_apps_is_not_an_empty_list() {
        assert_eq!(
            parse_installed(Some(r#"["frappe", "x"]"#)).unwrap(),
            ["frappe", "x"]
        );
        for raw in [None, Some(""), Some("[]"), Some("{"), Some(r#"["x"]"#)] {
            assert!(parse_installed(raw).is_err(), "{raw:?}");
        }
    }
}
