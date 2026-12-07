//! `utils/change_log.py`: `get_versions`, `get_change_log`, `update_last_known_versions` (boot.md §2.2, gaps C6).

use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use karat_sdk::hooks;
use serde_json::{Map, Value as Json};

/// `__version__` dari `<app>/__init__.py` (`frappe.get_attr(app + ".__version__")`), `"0.0.1"` bila tidak ada.
fn app_version(apps: Option<&karat_core::AppFiles>, app: &str) -> String {
    let text = apps
        .and_then(|a| a.read_to_string(app, "__init__.py").ok().flatten())
        .unwrap_or_default();
    parse_version(&text).unwrap_or_else(|| "0.0.1".into())
}

/// Baris `__version__ = "x"` (kutip tunggal atau ganda) di modul Python.
pub fn parse_version(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("__version__")?.trim_start();
        let rest = rest.strip_prefix('=')?.trim();
        let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let inner = &rest[1..];
        let end = inner.find(quote)?;
        Some(inner[..end].to_owned())
    })
}

/// `get_versions()`: per app terpasang `title`, `description`, `branch`, `color`, `logo`, `version`.
///
/// `branch` selalu `""`: upstream menjalankan `git -C ../apps/<app> rev-parse --abbrev-ref HEAD` yang gagal di
/// oracle (source app tanpa `.git`); `var/apps` Karat juga tanpa `.git` (STUB S-BOOT-19). Karena `branch` bukan
/// `"master"`, `branch_version` dicari dari hook `"_version"` yang tidak pernah ada.
pub async fn get_versions(ctx: &mut Ctx) -> FrappeResult<Map<String, Json>> {
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let paths = karat_http::ServerPaths::of(ctx);
    let mut out = Map::new();
    for app in installed.iter() {
        let h = hooks::app_hooks(app).map_err(FrappeError::internal)?;
        let first = |k: &str| h.list(k).first().cloned().unwrap_or(Json::Null);
        let logo = match h.list("add_to_apps_screen").first() {
            Some(screen) if screen.get("logo").is_some_and(karat_core::pystr::truthy) => {
                screen.get("logo").cloned().unwrap_or(Json::Null)
            }
            _ => match h.list("app_logo_url").first() {
                Some(l) => l.clone(),
                None => Json::Null,
            },
        };
        let mut v = Map::new();
        v.insert("title".into(), first("app_title"));
        v.insert("description".into(), first("app_description"));
        // STUB S-BOOT-19 (branch)
        v.insert("branch".into(), Json::String(String::new()));
        v.insert("color".into(), first("app_color"));
        v.insert("logo".into(), logo);
        v.insert(
            "version".into(),
            Json::String(app_version(paths.as_ref().map(|p| &p.apps), app)),
        );
        out.insert(app.clone(), Json::Object(v));
    }
    Ok(out)
}

/// `bootinfo.versions = {k: v["version"] ...}`.
pub fn version_map(versions: &Map<String, Json>) -> Map<String, Json> {
    versions
        .iter()
        .map(|(k, v)| (k.clone(), v.get("version").cloned().unwrap_or(Json::Null)))
        .collect()
}

/// `get_change_log()` untuk boot segar.
///
/// - Setup belum selesai: `[]`.
/// - `User.last_known_versions` kosong/NULL: `update_last_known_versions()` (tulis `json.dumps(get_versions())`
///   tanpa commit; ikut ter-commit oleh pembuatan CSRF di `/desk`, `sessions.py:get_csrf_token`), lalu `[]`.
/// - Versi semua app sama: `[]`.
/// - Ada versi yang berbeda: STUB S-BOOT-19, D-4 (`get_change_log_for_app` membaca folder `change_log/` app
///   dan membandingkan `semantic_version`, belum di-port).
pub async fn get_change_log(
    ctx: &mut Ctx,
    user: &str,
    setup_complete: bool,
    versions: &Map<String, Json>,
) -> FrappeResult<Json> {
    if !setup_complete {
        return Ok(Json::Array(Vec::new()));
    }
    let raw = super::query::pluck_json(
        ctx,
        "SELECT `last_known_versions` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user)],
    )
    .await?
    .into_iter()
    .next()
    .unwrap_or(Json::Null);
    let text = match &raw {
        Json::String(s) if !s.is_empty() => s.clone(),
        _ => "{}".into(),
    };
    let last: Json = serde_json::from_str(&text).map_err(|e| {
        FrappeError::new(
            karat_core::ExcType::ValueError,
            format!("last_known_versions bukan JSON: {e}"),
        )
    })?;
    let empty = match &last {
        Json::Object(m) => m.is_empty(),
        Json::Array(a) => a.is_empty(),
        Json::Null => true,
        _ => false,
    };
    if empty {
        update_last_known_versions(ctx, user, versions).await?;
        return Ok(Json::Array(Vec::new()));
    }
    for (app, opts) in versions {
        let from = last
            .get(app)
            .and_then(|v| v.get("version"))
            .filter(|v| karat_core::pystr::truthy(v))
            .cloned()
            .unwrap_or_else(|| Json::String("0.0.1".into()));
        let to = opts.get("version").cloned().unwrap_or(Json::Null);
        if from != to {
            // STUB S-BOOT-19
            return Err(ctx.not_implemented(format!(
                "change_log Desk untuk {app} {from} -> {to} (get_change_log_for_app)"
            )));
        }
    }
    Ok(Json::Array(Vec::new()))
}

/// `update_last_known_versions()`: `frappe.db.set_value("User", user, "last_known_versions",
/// json.dumps(get_versions()), update_modified=False)` tanpa commit.
async fn update_last_known_versions(
    ctx: &mut Ctx,
    user: &str,
    versions: &Map<String, Json>,
) -> FrappeResult<()> {
    let text = karat_core::json::py_json_dumps(&Json::Object(versions.clone()));
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabUser` SET `last_known_versions` = ? WHERE `name` = ?",
        &[Value::from(text.as_str()), Value::from(user)],
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_version_modul() {
        assert_eq!(
            parse_version("import os\n__version__ = \"16.63.1\"\n"),
            Some("16.63.1".into())
        );
        assert_eq!(parse_version("__version__='0.0.1'"), Some("0.0.1".into()));
        assert_eq!(parse_version("version = 1"), None);
    }

    #[test]
    fn versions_map() {
        let mut v = Map::new();
        v.insert(
            "frappe".into(),
            serde_json::json!({"title": "Frappe Framework", "version": "16.63.1"}),
        );
        assert_eq!(
            Json::Object(version_map(&v)),
            serde_json::json!({"frappe": "16.63.1"})
        );
    }
}
