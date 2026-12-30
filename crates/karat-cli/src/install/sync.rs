//! `frappe/model/sync.py:sync_for` and `get_doc_files` (v16.63.1): the standard document files of one app, imported in
//! order.
//!
//! The upstream `os.listdir` order depends on the file system; here directory names are sorted (DEV-61). The fixed list
//! at the start of `sync_for("frappe")` is exactly the same as upstream.
//!
//! Only DocType, Report, Workspace, Print Format, and Print Style are imported so far ([`IMPORTERS`]; other stages add
//! their types, docs/m6/interfaces.md section 7). When `frappe` is installed, only its DocTypes: other types are
//! reported in [`SyncReport::unsupported`] because their rows come from the seed (U5 option B). Types without an
//! importer in other apps are rejected so that they do not get lost silently. During migrate a file of such a type,
//! from any app, is rejected if it has to be imported, and skipped if the DB is already up to date.

use super::import_file::{ImportOpts, import_file_by_path, is_current, read_docs};
use karat_core::{AppFiles, Ctx, ExcType, FrappeError, FrappeResult};
use karat_doc::pyval;
use karat_meta::modules::{DoctypeDir, file_items, scrub};
use karat_sdk::hooks::Hooks;
use std::io::{IsTerminal, Write};

/// Arguments of `sync_for`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncOpts {
    pub force: bool,
    pub reset_permissions: bool,
}

/// Result of `sync_for`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// The imported `(doctype, name)` pairs, in import order.
    pub imported: Vec<(String, String)>,
    /// Files skipped because their hash or `modified` is the same.
    pub skipped: usize,
    /// The `(doctype, path)` pairs of frappe whose rows come from the seed.
    pub unsupported: Vec<(String, String)>,
}

/// DocTypes that have a file importer.
pub const IMPORTERS: &[&str] = &[
    karat_doc::doctype::DOCTYPE,
    karat_doc::report::DOCTYPE,
    karat_doc::workspace::DOCTYPE,
    karat_doc::print_style::DOCTYPE,
    "Print Format",
];

/// Files of frappe that must go in first during install (83-133): `(module, DocType)`.
const FRAPPE_FIRST: [(&str, &[&str]); 4] = [
    (
        "core",
        &[
            "docfield",
            "docperm",
            "doctype_action",
            "doctype_link",
            "doctype_state",
            "role",
            "has_role",
            "doctype",
            "mcp_access_role",
            "user",
            "docshare",
            "custom_docperm",
            "docperm",
            "permission_type",
        ],
    ),
    ("custom", &["custom_field", "property_setter"]),
    (
        "website",
        &[
            "web_form",
            "web_template",
            "web_form_field",
            "portal_menu_item",
        ],
    ),
    (
        "desk",
        &[
            "number_card",
            "dashboard_chart",
            "dashboard",
            "onboarding_permission",
            "onboarding_step",
            "onboarding_step_map",
            "module_onboarding",
            "workspace_link",
            "workspace_chart",
            "workspace_shortcut",
            "workspace_quick_list",
            "workspace_number_card",
            "workspace_custom_block",
            "workspace",
            "workspace_sidebar",
            "workspace_sidebar_item",
            "sidebar_item_type",
            "sidebar_allowed_item_type",
            "sidebar_item",
            "sidebar",
        ],
    ),
];

/// `IMPORTABLE_DOCTYPES` (18-47): `(module, DocType)`.
const IMPORTABLE_DOCTYPES: [(&str, &str); 23] = [
    ("core", "permission_type"),
    ("core", "doctype"),
    ("core", "page"),
    ("core", "report"),
    ("desk", "dashboard_chart_source"),
    ("printing", "print_format"),
    ("website", "web_page"),
    ("website", "website_theme"),
    ("website", "web_form"),
    ("website", "web_template"),
    ("email", "notification"),
    ("printing", "print_style"),
    ("desk", "workspace"),
    ("desk", "workspace_sidebar"),
    ("desk", "sidebar_item_type"),
    ("desk", "sidebar"),
    ("desk", "onboarding_step"),
    ("desk", "module_onboarding"),
    ("desk", "form_tour"),
    ("custom", "client_script"),
    ("core", "server_script"),
    ("custom", "custom_field"),
    ("custom", "property_setter"),
];

/// `APP_ROOTED_DOCTYPES` (62).
const APP_ROOTED_DOCTYPES: [&str; 2] = ["dock", "sidebar"];

/// `sync_for(app_name, force, reset_permissions)`. Every imported file is committed at once.
pub async fn sync_for(ctx: &mut Ctx, app: &str, opts: &SyncOpts) -> FrappeResult<SyncReport> {
    let paths = super::server_paths(ctx)?;
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    let files = doc_files(&paths.apps, app, &extra_types(&hooks))?;
    check_desktop_icons(ctx, &paths.apps, app).await?;
    let import = ImportOpts {
        force: opts.force,
        ignore_version: true,
        reset_permissions: opts.reset_permissions,
        pre_process: false,
    };
    let mut report = SyncReport::default();
    for (i, rel) in files.iter().enumerate() {
        let ids: Vec<(String, String)> = read_docs(ctx, app, rel)?
            .unwrap_or_default()
            .iter()
            .map(|d| {
                let text = |k: &str| d.get(k).map(|v| pyval::cstr(&pyval::from_json(v)));
                (
                    text("doctype").unwrap_or_default(),
                    text("name").unwrap_or_default(),
                )
            })
            .collect();
        if let Some((doctype, _)) = ids.iter().find(|(dt, _)| !has_importer(ctx, app, dt)) {
            check_importable(ctx, app, rel, doctype).await?;
            if ctx.flags.in_migrate {
                report.skipped += 1;
            } else {
                report
                    .unsupported
                    .push((doctype.clone(), DoctypeDir::bench_path(app, rel)));
            }
        } else if import_file_by_path(ctx, app, rel, &import).await? {
            super::commit(ctx).await?;
            report.imported.extend(ids);
        } else {
            report.skipped += 1;
        }
        progress_bar(&format!("Updating DocTypes for {app}"), i, files.len());
    }
    if !files.is_empty() {
        println!();
    }
    Ok(report)
}

/// This process imports files of `app` with type `doctype`. While frappe is installed only DocType; the rest comes from
/// the seed.
fn has_importer(ctx: &Ctx, app: &str, doctype: &str) -> bool {
    IMPORTERS.contains(&doctype)
        && (app != "frappe" || ctx.flags.in_migrate || doctype == karat_doc::doctype::DOCTYPE)
}

/// Types without an importer: during install those of frappe come from the seed, during migrate those already up to
/// date need no import. Otherwise D-4.
pub(super) async fn check_importable(
    ctx: &mut Ctx,
    app: &str,
    rel: &str,
    doctype: &str,
) -> FrappeResult<()> {
    if has_importer(ctx, app, doctype) {
        return Ok(());
    }
    let present = if ctx.flags.in_migrate {
        is_current(ctx, app, rel).await?
    } else {
        app == "frappe"
    };
    if present {
        return Ok(());
    }
    // STUB S-DOC-12: the importer of this type comes together with its user (interfaces.md section 7).
    Err(FrappeError::not_implemented(format!(
        "importing {doctype} from an app file ({})",
        DoctypeDir::bench_path(app, rel)
    )))
}

/// `frappe.scrub(dt)` of every entry of the `importable_doctypes` hook.
pub(super) fn extra_types(hooks: &Hooks) -> Vec<String> {
    hooks
        .strs("importable_doctypes")
        .into_iter()
        .map(scrub)
        .collect()
}

/// `import_desktop_icon_fixtures(app)` (`desktop_icon.py` 441-454): the `desktop_icon/` files are only imported if
/// `Desktop Settings.desktop_page` selects `Desktop Icons`; its default is `Apps`. During migrate a file that is
/// already up to date in the DB does not have to be imported.
pub(super) async fn check_desktop_icons(
    ctx: &mut Ctx,
    files: &AppFiles,
    app: &str,
) -> FrappeResult<()> {
    if !files.is_dir(app, "desktop_icon") || !super::uses_desktop_icons(ctx).await? {
        return Ok(());
    }
    let mut present = ctx.flags.in_migrate;
    if present {
        for name in sorted_dir(files, app, "desktop_icon")? {
            present = present && is_current(ctx, app, &format!("desktop_icon/{name}")).await?;
        }
    }
    if present {
        return Ok(());
    }
    // STUB S-DOC-12: the Desktop Icon controller is not ported yet.
    Err(FrappeError::not_implemented(format!(
        "import_desktop_icon_fixtures {app}"
    )))
}

/// `frappe.get_module_list(app)`: the lines of `modules.txt`.
pub(crate) fn module_list(files: &AppFiles, app: &str) -> FrappeResult<Vec<String>> {
    let text = files
        .read_to_string(app, "modules.txt")
        .map_err(FrappeError::internal)?;
    Ok(text.as_deref().map(file_items).unwrap_or_default())
}

/// `os.listdir(<app>/<rel>)`, sorted; empty if `rel` does not exist or is not a directory
/// (`doctype/__init__.py/list_filter`).
pub(crate) fn sorted_dir(files: &AppFiles, app: &str, rel: &str) -> FrappeResult<Vec<String>> {
    let mut names = files
        .list_dir(app, rel)
        .map_err(FrappeError::internal)?
        .unwrap_or_default();
    names.sort_unstable();
    Ok(names)
}

/// The file list of `sync_for`, relative to the app package.
pub(super) fn doc_files(
    files: &AppFiles,
    app: &str,
    extra: &[String],
) -> FrappeResult<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    if app == "frappe" {
        let doctype = |module: &str, dt: &str| format!("{module}/doctype/{dt}/{dt}.json");
        // The first part uses `append` without checking what is already there: `docperm` twice, the importer skips the
        // second.
        for (module, names) in FRAPPE_FIRST {
            out.extend(names.iter().map(|dt| doctype(module, dt)));
        }
        for (module, dt) in IMPORTABLE_DOCTYPES {
            push_new(&mut out, doctype(module, dt));
        }
    }
    let modules: Vec<String> = module_list(files, app)?.iter().map(|m| scrub(m)).collect();
    for module in &modules {
        module_files(files, app, module, extra, &mut out)?;
    }
    check_module_folders(files, app, extra, &modules)?;
    for dt in APP_ROOTED_DOCTYPES {
        walk(files, app, dt, &mut out)?;
    }
    Ok(out)
}

/// `get_doc_files(files, <module folder>)`.
fn module_files(
    files: &AppFiles,
    app: &str,
    module: &str,
    extra: &[String],
    out: &mut Vec<String>,
) -> FrappeResult<()> {
    let folders = IMPORTABLE_DOCTYPES.iter().map(|(_, dt)| *dt);
    for dt in folders.chain(extra.iter().map(String::as_str)) {
        walk(files, app, &format!("{module}/{dt}"), out)?;
    }
    // `doctype/<doctype>/{list_filter,kanban_board}/<name>.json` and `doctype_settings_map/<name>.json`.
    let doctypes = sorted_dir(files, app, &format!("{module}/doctype"))?;
    for folder in ["list_filter", "kanban_board"] {
        for dt in &doctypes {
            let dir = format!("{module}/doctype/{dt}/{folder}");
            json_files(files, app, &dir, out)?;
        }
    }
    json_files(files, app, &format!("{module}/doctype_settings_map"), out)
}

/// A folder with importable files must be a module of `modules.txt`. Upstream imports every module as a Python package
/// (`frappe.get_module("<app>.<module>")`), so a misnamed folder becomes a `ModuleNotFoundError`. Here the extra folder
/// is rejected, not the module without a folder: the embedded package does not carry folders that only hold Python
/// files.
fn check_module_folders(
    files: &AppFiles,
    app: &str,
    extra: &[String],
    modules: &[String],
) -> FrappeResult<()> {
    for dir in sorted_dir(files, app, "")? {
        if modules.contains(&dir) || !files.is_dir(app, &dir) {
            continue;
        }
        let mut found = Vec::new();
        module_files(files, app, &dir, extra, &mut found)?;
        if let Some(file) = found.first() {
            return Err(FrappeError::new(
                ExcType::ModuleNotFoundError,
                format!("{app}/{file}: folder {dir} does not match any module in modules.txt"),
            ));
        }
    }
    Ok(())
}

fn push_new(out: &mut Vec<String>, path: String) {
    if !out.contains(&path) {
        out.push(path);
    }
}

/// `<dir>/<docname>/<docname>.json` (`get_doc_files` 179-188).
fn walk(files: &AppFiles, app: &str, dir: &str, out: &mut Vec<String>) -> FrappeResult<()> {
    for name in sorted_dir(files, app, dir)? {
        let path = format!("{dir}/{name}/{name}.json");
        // `exists` answers "not there" for a symlink that leaves the root, so its document would get lost silently.
        if files
            .mtime(app, &path)
            .map_err(FrappeError::internal)?
            .is_some()
        {
            push_new(out, path);
        }
    }
    Ok(())
}

/// `<dir>/*.json`.
fn json_files(files: &AppFiles, app: &str, dir: &str, out: &mut Vec<String>) -> FrappeResult<()> {
    for name in sorted_dir(files, app, dir)? {
        if name.ends_with(".json") && !name.starts_with('.') {
            push_new(out, format!("{dir}/{name}"));
        }
    }
    Ok(())
}

/// `update_progress_bar(txt, i, l)` (`utils/__init__.py` 713-738). The terminal width is not read: 20 columns in a
/// terminal, 40 outside one.
fn progress_bar(text: &str, i: usize, len: usize) {
    let line = if std::env::var_os("CI").is_some_and(|v| !v.is_empty()) {
        format!("{}.", if i == 0 { text } else { "" })
    } else {
        let width = if std::io::stdout().is_terminal() {
            20
        } else {
            40
        };
        let done = (i + 1) * width / len.max(1);
        let percent = (i + 1) * 100 / len.max(1);
        format!("\r{text:<36}: [{:<width$}] {percent}%", "=".repeat(done))
    };
    // Output closed by its reader does not fail the installation.
    let mut out = std::io::stdout();
    let _ = out.write_all(line.as_bytes()).and_then(|()| out.flush());
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::post_schema_updates::{dashboard_files, fixture_files};
    use karat_core::AppSource;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    fn embedded() -> AppFiles {
        karat_http::layered_apps(std::path::PathBuf::from("/tidak/ada"), Vec::new())
    }

    /// The start of the frappe list follows the order of `sync_for`, no DocType is missing, and the DocTypes of the
    /// fixed list are not repeated by the module walk.
    #[test]
    fn frappe_file_order() {
        let files = doc_files(&embedded(), "frappe", &[]).unwrap();
        let name = |i: usize| files[i].rsplit('/').next().unwrap();
        assert_eq!(name(0), "docfield.json");
        assert_eq!(name(7), "doctype.json");
        assert_eq!(name(8), "mcp_access_role.json");
        assert_eq!(
            files[13],
            "core/doctype/permission_type/permission_type.json"
        );
        assert_eq!(files[14], "custom/doctype/custom_field/custom_field.json");
        assert_eq!(files[20], "desk/doctype/number_card/number_card.json");
        assert_eq!(files[39], "desk/doctype/sidebar/sidebar.json");
        // `permission_type` is already in the fixed list, so `page` is next.
        assert_eq!(files[40], "core/doctype/page/page.json");
        let count = |p: &str| files.iter().filter(|f| *f == p).count();
        assert_eq!(count("core/doctype/docperm/docperm.json"), 2);
        assert_eq!(count("core/doctype/doctype/doctype.json"), 1);
        let doctypes = files
            .iter()
            .filter(|f| f.split('/').nth(1) == Some("doctype"))
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(doctypes.len(), 333);
        // Docks rooted in the app come after all modules.
        assert!(files.last().unwrap().starts_with("dock/"));
    }

    /// A module folder that is not in `modules.txt` is rejected; other folders and modules without a folder are not.
    #[test]
    fn folder_outside_modules_txt() {
        let root = std::env::temp_dir().join(format!("karat-s07-folder-{}", std::process::id()));
        let app = root.join("uji/uji");
        let write = |rel: &str, text: &str| {
            let path = app.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("modules.txt", "Modul Satu\nTanpa Folder\n");
        write("modul_satu/doctype/a/a.json", "{}");
        write("fixtures/role.json", "[]");
        write("public/js/a.js", "");
        write("dock/uji/uji.json", "{}");
        let files = karat_http::layered_apps(root.clone(), Vec::new());
        assert_eq!(
            doc_files(&files, "uji", &[]).unwrap(),
            ["modul_satu/doctype/a/a.json", "dock/uji/uji.json"]
        );
        write("modul_stau/report/b/b.json", "{}");
        let e = doc_files(&files, "uji", &[]).unwrap_err();
        assert_eq!(e.exc, ExcType::ModuleNotFoundError);
        assert!(
            e.message
                .starts_with("uji/modul_stau/report/b/b.json: folder modul_stau ")
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A file in the place of a directory, `__pycache__`, and symlinks in every folder that is walked.
    #[test]
    fn folder_content_other_than_documents() {
        let root = std::env::temp_dir().join(format!("karat-s07-isi-{}", std::process::id()));
        let app = root.join("uji/uji");
        let write = |path: PathBuf, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(app.join("modules.txt"), "Modul\n");
        for dir in [
            "modul/doctype",
            "modul/report",
            "modul/doctype/a/list_filter",
            "modul/dashboard_chart",
            "modul/modul_dashboard",
            "fixtures",
            "dock",
        ] {
            write(app.join(dir).join("__init__.py"), "");
            write(app.join(dir).join(".DS_Store"), "x");
            write(
                app.join(dir).join("__pycache__/__init__.cpython-314.pyc"),
                "x",
            );
        }
        write(app.join("modul/doctype/a/a.json"), "{}");
        write(app.join("modul/doctype/a/list_filter/f.json"), "{}");
        write(app.join("modul/doctype/tanpa_json/x.py"), "");
        write(app.join("modul/dashboard_chart/c/c.json"), "{}");
        write(app.join("fixtures/role.json"), "[]");
        // `kanban_board` and `number_card` are files, `custom` does not exist.
        write(app.join("modul/doctype/a/kanban_board"), "");
        write(app.join("modul/number_card"), "");
        // Symlinks inside the root are followed, broken symlinks are skipped.
        write(root.join("uji/lain/b/b.json"), "{}");
        symlink("../../../lain/b", app.join("modul/doctype/b")).unwrap();
        symlink("tidak_ada", app.join("modul/doctype/putus")).unwrap();
        let files = karat_http::layered_apps(root.clone(), Vec::new());
        assert_eq!(
            doc_files(&files, "uji", &[]).unwrap(),
            [
                "modul/doctype/a/a.json",
                "modul/doctype/b/b.json",
                "modul/doctype/a/list_filter/f.json"
            ]
        );
        assert_eq!(fixture_files(&files, "uji").unwrap(), ["role.json"]);
        assert_eq!(
            dashboard_files(&files, "uji").unwrap(),
            ["modul/dashboard_chart/c/c.json"]
        );
        assert!(
            sorted_dir(&files, "uji", "modul/custom")
                .unwrap()
                .is_empty()
        );

        // A symlink out of the root is rejected (`AppFiles`), not skipped.
        let outside = std::env::temp_dir().join(format!("karat-s07-luar-{}", std::process::id()));
        write(outside.join("c/c.json"), "{}");
        let link = app.join("modul/doctype/c");
        symlink(outside.join("c"), &link).unwrap();
        let e = doc_files(&files, "uji", &[]).unwrap_err();
        assert!(e.message.contains("outside the app root"), "{}", e.message);
        std::fs::remove_file(&link).unwrap();
        symlink(outside.join("c"), app.join("modul/dashboard_chart/d")).unwrap();
        let e = dashboard_files(&files, "uji").unwrap_err();
        assert!(e.message.contains("outside the app root"), "{}", e.message);
        std::fs::remove_dir_all(&root).unwrap();
        std::fs::remove_dir_all(&outside).unwrap();
    }

    /// The tree on disk and the embedded package give the same list; skipped if `var/apps` does not exist.
    #[test]
    fn tree_and_pack_match() {
        let apps = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var/apps");
        if !apps.join("frappe/frappe/modules.txt").is_file() {
            eprintln!("var/apps does not exist, skipped");
            return;
        }
        let tree = AppFiles::new(apps);
        let pack = embedded();
        assert!(matches!(tree.source("frappe"), Some(AppSource::Dir(_))));
        assert!(matches!(pack.source("frappe"), Some(AppSource::Pack(_))));
        for (name, list) in [
            (
                "doc_files",
                (|f| doc_files(f, "frappe", &[])) as fn(&AppFiles) -> FrappeResult<Vec<String>>,
            ),
            ("fixture_files", |f| fixture_files(f, "frappe")),
            ("dashboard_files", |f| dashboard_files(f, "frappe")),
        ] {
            assert_eq!(list(&tree).unwrap(), list(&pack).unwrap(), "{name}");
        }
    }

    /// Within one module the directory names are sorted (DEV-61).
    #[test]
    fn order_within_module_is_lexicographic() {
        let files = doc_files(&embedded(), "frappe", &[]).unwrap();
        let found: Vec<&String> = files
            .iter()
            .filter(|f| f.starts_with("automation/doctype/"))
            .collect();
        let mut sorted = found.clone();
        sorted.sort_unstable();
        assert!(found.len() > 5);
        assert_eq!(found, sorted);
    }
}
