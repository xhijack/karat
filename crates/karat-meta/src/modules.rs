//! Map module -> app (`frappe/__init__.py:setup_module_map`, `modules/utils.py:get_module_app`) and the path of
//! DocType modules (`get_module_path`, `load_doctype_module`).
//!
//! Requests and jobs only see the modules of installed apps; CLI commands see all apps in the bench (`sites/apps.txt`),
//! in Karat the apps in `KARAT_APPS` and in the binary (D-3). The order is frappe, then installed apps, then other
//! apps. A later app overwrites a module of the same name (like `module_app[module] = app` upstream).

use crate::error::MetaError;
use karat_core::AppFiles;

/// `frappe.scrub(txt)`.
pub fn scrub(txt: &str) -> String {
    txt.replace([' ', '-'], "_").to_lowercase()
}

/// `get_file_items(path)`: lines without surrounding whitespace, without blank lines and `#` comments.
pub fn file_items(text: &str) -> Vec<String> {
    karat_core::pystr::splitlines(text.trim())
        .into_iter()
        .filter(|p| !p.trim().is_empty() && !p.starts_with('#'))
        .map(|p| p.trim().to_owned())
        .collect()
}

/// All apps in `apps`, installed apps first (`get_all_apps`).
fn bench_apps(apps: &AppFiles, installed: &[String]) -> Vec<String> {
    let mut out = installed.to_vec();
    for app in apps.apps() {
        if !out.contains(&app) {
            out.push(app);
        }
    }
    out
}

/// Apps whose modules are visible from `ctx`:
/// `setup_module_map(include_all_apps=not (is_request or is_job or in_migrate))` (`frappe/__init__.py` 224). CLI
/// commands need the app that is being installed, which is not in `installed_apps` yet.
pub async fn visible_apps(
    ctx: &mut karat_core::Ctx,
    apps: &AppFiles,
) -> Result<Vec<String>, MetaError> {
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let cli = ctx.request.is_none() && ctx.job().is_none() && !ctx.flags.in_migrate;
    Ok(if cli {
        bench_apps(apps, &installed)
    } else {
        installed.to_vec()
    })
}

/// `get_module_app(module)`: the app that owns the module among frappe and `visible` ([`visible_apps`], or the
/// installed apps for the request path), otherwise `Module X not found` (DoesNotExistError).
pub fn module_app(apps: &AppFiles, visible: &[String], module: &str) -> Result<String, MetaError> {
    let wanted = scrub(module);
    let mut found: Option<&str> = None;
    let others = visible
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "frappe");
    for app in std::iter::once("frappe").chain(others) {
        let Ok(Some(text)) = apps.read_to_string(app, "modules.txt") else {
            continue;
        };
        if file_items(&text).iter().any(|m| scrub(m) == wanted) {
            found = Some(app);
        }
    }
    found
        .map(str::to_owned)
        .ok_or_else(|| MetaError::ModuleNotFound(module.to_owned()))
}

/// Python package name of the DocType directory `<app>.<scrub(module)>.doctype.<scrub(doctype)>` (`get_module_name`
/// without the last component), for the `ModuleNotFoundError` message of `load_doctype_module`. The app comes from
/// [`visible_apps`]; outside the request pipeline (without `ServerPaths`) None.
pub async fn doctype_package(
    ctx: &mut karat_core::Ctx,
    module: &str,
    doctype: &str,
) -> Result<Option<String>, MetaError> {
    let Some(paths) = karat_http::ServerPaths::of(ctx) else {
        return Ok(None);
    };
    let visible = visible_apps(ctx, &paths.apps).await?;
    let app = module_app(&paths.apps, &visible, module)?;
    Ok(Some(format!(
        "{}.{}.doctype.{}",
        scrub(&app),
        scrub(module),
        scrub(doctype)
    )))
}

/// Location of a DocType module: the app and the path relative to the app package
/// (`<scrub(module)>/doctype/<scrub(name)>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctypeDir {
    pub app: String,
    /// Relative to `frappe.get_app_path(app)`.
    pub dir: String,
}

impl DoctypeDir {
    /// `get_module_path(module, "doctype", scrub(name))`.
    pub fn resolve(
        apps: &AppFiles,
        installed: &[String],
        module: &str,
        doctype: &str,
    ) -> Result<Self, MetaError> {
        let app = module_app(apps, installed, module)?;
        Ok(Self {
            app,
            dir: format!("{}/doctype/{}", scrub(module), scrub(doctype)),
        })
    }

    /// Path relative to the app package for the file `name` in the DocType directory
    /// (`os.path.join(path, scrub(fname))`).
    pub fn file(&self, fname: &str) -> String {
        format!("{}/{}", self.dir, scrub(fname))
    }

    /// Path relative to the bench for the comment `/* Adding ... */` (`path.replace(bench_path, "")`).
    pub fn bench_path(app: &str, rel: &str) -> String {
        format!("apps/{app}/{app}/{rel}")
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// G1B-4: an app that is in the binary or `KARAT_APPS` but is not installed gives no modules to requests.
    #[test]
    fn module_of_uninstalled_app_not_visible() {
        let root = std::env::temp_dir().join(format!("karat-modul-{}", std::process::id()));
        for (app, modules) in [
            ("frappe", "Core\nDesk\n"),
            ("satu", "Uji Satu\nDesk\n"),
            ("dua", "Uji Dua\n"),
        ] {
            let dir = root.join(app).join(app);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("modules.txt"), modules).unwrap();
        }
        let files = AppFiles::layered(&root, Vec::new());
        let installed = ["frappe".to_owned(), "satu".to_owned()];
        let app = |visible: &[String], module: &str| module_app(&files, visible, module);
        assert_eq!(app(&installed, "Uji Satu").unwrap(), "satu");
        assert_eq!(app(&installed, "Core").unwrap(), "frappe");
        // Modules with the same name: the later app wins.
        assert_eq!(app(&installed, "Desk").unwrap(), "satu");
        assert_eq!(app(&[], "Desk").unwrap(), "frappe");
        assert!(matches!(
            app(&installed, "Uji Dua"),
            Err(MetaError::ModuleNotFound(m)) if m == "Uji Dua"
        ));
        let bench = bench_apps(&files, &installed);
        assert_eq!(app(&bench, "Uji Dua").unwrap(), "dua");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn scrub_like_frappe() {
        assert_eq!(scrub("Karat Fixtures"), "karat_fixtures");
        assert_eq!(scrub("KT-Simple Doc"), "kt_simple_doc");
        assert_eq!(scrub("regional/Indonesia.js"), "regional/indonesia.js");
    }

    #[test]
    fn file_items_drops_blanks_and_comments() {
        assert_eq!(file_items("Core\n\n# x\n Website \n"), ["Core", "Website"]);
    }
}
