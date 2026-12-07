//! Peta module -> app (`frappe/__init__.py:setup_module_map`, `modules/utils.py:get_module_app`) dan path
//! modul DocType (`get_module_path`, `load_doctype_module`).
//!
//! Upstream membaca `modules.txt` semua app di bench (`sites/apps.txt`, frappe selalu pertama). Karat membaca app
//! di `KARAT_APPS` (D-3): frappe dulu, lalu app terpasang, lalu app lain di root. App yang belakangan menimpa
//! modul bernama sama (seperti `module_app[module] = app` upstream).

use crate::error::MetaError;
use karat_core::AppFiles;

/// `frappe.scrub(txt)`.
pub fn scrub(txt: &str) -> String {
    txt.replace([' ', '-'], "_").to_lowercase()
}

/// `get_file_items(path)`: baris tanpa spasi tepi, tanpa baris kosong dan komentar `#`.
pub fn file_items(text: &str) -> Vec<String> {
    karat_core::pystr::splitlines(text.trim())
        .into_iter()
        .filter(|p| !p.trim().is_empty() && !p.starts_with('#'))
        .map(|p| p.trim().to_owned())
        .collect()
}

/// Urutan app seperti `get_all_apps`: frappe dulu, lalu app terpasang, lalu app lain di root `KARAT_APPS`.
fn bench_apps(apps: &AppFiles, installed: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec!["frappe".into()];
    for a in installed.iter().cloned().chain(apps.apps()) {
        if !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

/// `get_module_app(module)`: app pemilik module, atau `Module X not found` (DoesNotExistError).
pub fn module_app(
    apps: &AppFiles,
    installed: &[String],
    module: &str,
) -> Result<String, MetaError> {
    let wanted = scrub(module);
    let mut found: Option<String> = None;
    for app in bench_apps(apps, installed) {
        let Ok(Some(text)) = apps.read_to_string(&app, "modules.txt") else {
            continue;
        };
        if file_items(&text).iter().any(|m| scrub(m) == wanted) {
            found = Some(app);
        }
    }
    found.ok_or_else(|| MetaError::ModuleNotFound(module.to_owned()))
}

/// Nama paket Python direktori DocType `<app>.<scrub(module)>.doctype.<scrub(doctype)>` (`get_module_name` tanpa
/// komponen terakhir), untuk pesan `ModuleNotFoundError` `load_doctype_module`. App dari `KARAT_APPS` (D-3) dan
/// `installed_apps` site; di luar pipeline request (tanpa `ServerPaths`) None.
pub async fn doctype_package(
    ctx: &mut karat_core::Ctx,
    module: &str,
    doctype: &str,
) -> Result<Option<String>, MetaError> {
    let Some(paths) = karat_http::ServerPaths::of(ctx) else {
        return Ok(None);
    };
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let app = module_app(&paths.apps, &installed, module)?;
    Ok(Some(format!(
        "{}.{}.doctype.{}",
        scrub(&app),
        scrub(module),
        scrub(doctype)
    )))
}

/// Lokasi modul DocType: app dan path relatif ke paket app (`<scrub(module)>/doctype/<scrub(name)>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctypeDir {
    pub app: String,
    /// Relatif ke `frappe.get_app_path(app)`.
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

    /// Path relatif ke paket app untuk file `name` di direktori DocType (`os.path.join(path, scrub(fname))`).
    pub fn file(&self, fname: &str) -> String {
        format!("{}/{}", self.dir, scrub(fname))
    }

    /// Path relatif ke bench untuk komentar `/* Adding ... */` (`path.replace(bench_path, "")`).
    pub fn bench_path(app: &str, rel: &str) -> String {
        format!("apps/{app}/{app}/{rel}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_seperti_frappe() {
        assert_eq!(scrub("Karat Fixtures"), "karat_fixtures");
        assert_eq!(scrub("KT-Simple Doc"), "kt_simple_doc");
        assert_eq!(scrub("regional/Indonesia.js"), "regional/indonesia.js");
    }

    #[test]
    fn file_items_buang_kosong_dan_komentar() {
        assert_eq!(file_items("Core\n\n# x\n Website \n"), ["Core", "Website"]);
    }
}
