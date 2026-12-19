//! Layar apps (FR-AUTH-1, `home_page` login dan boot): port `apps.py:get_apps`, `get_route`, `is_desk_apps`,
//! `get_default_path`, `get_default_app`, dan `installed_applications.py:get_setup_wizard_completed_apps`,
//! `get_setup_wizard_not_required_apps`.
//!
//! Hook `add_to_apps_screen` dibaca dari manifest D-12 per app; `has_permission` dijalankan lewat port Rust
//! (`frappe.permissions.check_app_permission`); path lain dijawab D-4 (STUB S-AUTH-14).

use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// Baris `Installed Application` (child `Installed Applications.installed_applications`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub app_name: String,
    pub has_setup_wizard: bool,
    pub is_setup_complete: bool,
}

/// `frappe.client_cache.get_doc("Installed Applications").installed_applications` (urutan `idx`).
pub async fn installed_applications(ctx: &mut Ctx) -> FrappeResult<Vec<InstalledApp>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `app_name`, `has_setup_wizard`, `is_setup_complete` from `tabInstalled Application` \
         where `parent` = 'Installed Applications' and `parenttype` = 'Installed Applications' \
         and `parentfield` = 'installed_applications' order by `idx`",
        &[],
    )
    .await?;
    let flag =
        |r: &karat_db::Row, k: &str| r.get(k).and_then(Value::as_i64).is_some_and(|v| v != 0);
    Ok(rows
        .iter()
        .map(|r| InstalledApp {
            app_name: match r.get("app_name") {
                Some(Value::Str(s)) => s.clone(),
                _ => String::new(),
            },
            has_setup_wizard: flag(r, "has_setup_wizard"),
            is_setup_complete: flag(r, "is_setup_complete"),
        })
        .collect())
}

/// `apps.py:get_apps()`: app terpasang (urutan `installed_apps`) yang setup wizard-nya selesai atau tidak
/// dibutuhkan (atau user System Manager), selain frappe, dengan entri `add_to_apps_screen` yang lolos
/// `has_permission`.
pub async fn get_apps(ctx: &mut Ctx) -> FrappeResult<Vec<Json>> {
    let apps = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let mut setup: Option<Vec<InstalledApp>> = None;
    let mut is_system_manager: Option<bool> = None;
    let mut out = Vec::new();
    for app in apps.iter() {
        // Syarat pertama dan kedua dicek sebelum role (`and` Python berhenti lebih awal).
        if setup.is_none() {
            setup = Some(installed_applications(ctx).await?);
        }
        let rows = setup.as_deref().unwrap_or_default();
        let completed = rows
            .iter()
            .any(|a| a.app_name == *app && a.has_setup_wizard && a.is_setup_complete);
        let not_required = rows
            .iter()
            .any(|a| a.app_name == *app && !a.has_setup_wizard);
        if !completed && !not_required {
            let sm = match is_system_manager {
                Some(v) => v,
                None => {
                    let roles = karat_perm::roles::session_roles(ctx).await?;
                    let v = roles.iter().any(|r| r == "System Manager");
                    is_system_manager = Some(v);
                    v
                }
            };
            if !sm {
                continue;
            }
        }
        if app == "frappe" {
            continue;
        }
        let hooks = karat_sdk::hooks::app_hooks(app).map_err(FrappeError::internal)?;
        for detail in hooks.list("add_to_apps_screen") {
            let Some(detail) = detail.as_object() else {
                continue;
            };
            if let Some(path) = detail
                .get("has_permission")
                .filter(|v| karat_core::pystr::truthy(v))
                && !app_permission(ctx, path).await?
            {
                continue;
            }
            out.push(app_entry(app, detail));
        }
    }
    Ok(out)
}

/// Satu entri `get_apps` (`title` dan `setup_wizard_text` lewat `_()`, identitas untuk `en`).
fn app_entry(app: &str, detail: &Map<String, Json>) -> Json {
    let get = |k: &str| detail.get(k).cloned().unwrap_or(Json::Null);
    let setup_text = detail
        .get("setup_wizard_text")
        .filter(|v| karat_core::pystr::truthy(v))
        .cloned()
        .unwrap_or(Json::Null);
    let mut m = Map::new();
    m.insert("name".into(), Json::String(app.to_owned()));
    m.insert("logo".into(), get("logo"));
    m.insert("title".into(), get("title"));
    m.insert("route".into(), get("route"));
    m.insert("setup_wizard_text".into(), setup_text);
    Json::Object(m)
}

/// `frappe.get_attr(has_permission_path)()`.
async fn app_permission(ctx: &mut Ctx, path: &Json) -> FrappeResult<bool> {
    match path.as_str() {
        Some("frappe.permissions.check_app_permission") => {
            karat_perm::roles::check_app_permission(ctx).await
        }
        // STUB S-AUTH-14: has_permission add_to_apps_screen app lain belum punya port Rust.
        other => Err(ctx.not_implemented(format!(
            "has_permission add_to_apps_screen {}",
            other.unwrap_or_default()
        ))),
    }
}

/// Prapemeriksaan D-4 [`get_apps`] tanpa efek samping (K-M5-63 b, K-M5-70): entri `add_to_apps_screen` app
/// terpasang selain frappe dengan `has_permission` yang belum di-port (STUB S-AUTH-14), pesan sama dengan
/// [`app_permission`]. Lebih luas dari `get_apps` (tanpa syarat setup wizard dan System Manager), jadi D-4 yang
/// mungkin jatuh sesudah commit tengah (`get_default_path` di `set_user_info`/`update_password`) jatuh di sini
/// lebih dulu.
pub async fn hooks_d4_precheck(ctx: &mut Ctx) -> FrappeResult<()> {
    let apps = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    for app in apps.iter().filter(|a| a.as_str() != "frappe") {
        let hooks = karat_sdk::hooks::app_hooks(app).map_err(FrappeError::internal)?;
        for detail in hooks.list("add_to_apps_screen") {
            let Some(path) = detail
                .as_object()
                .and_then(|d| d.get("has_permission"))
                .filter(|v| karat_core::pystr::truthy(v))
            else {
                continue;
            };
            if path.as_str() != Some("frappe.permissions.check_app_permission") {
                // STUB S-AUTH-14: sama dengan [`app_permission`].
                return Err(ctx.not_implemented(format!(
                    "has_permission add_to_apps_screen {}",
                    path.as_str().unwrap_or_default()
                )));
            }
        }
    }
    Ok(())
}

/// `apps.py:get_default_app()`: `User.default_app` session user, lalu System Settings `default_app`.
pub async fn get_default_app(ctx: &mut Ctx) -> FrappeResult<Option<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `default_app` from `tabUser` where `name` = ? limit 1",
        &[Value::from(ctx.user.as_str())],
    )
    .await?;
    let user_app = rows
        .into_iter()
        .next()
        .and_then(|r| match r.get("default_app") {
            Some(Value::Str(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        });
    Ok(user_app.or_else(|| {
        ctx.system_settings
            .get_str("default_app")
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }))
}

/// `apps.py:get_route(app_name)`.
pub async fn get_route(ctx: &mut Ctx, app_name: &str) -> FrappeResult<String> {
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    if !installed.iter().any(|a| a == app_name) {
        return Ok("/apps".to_owned());
    }
    let hooks = karat_sdk::hooks::app_hooks(app_name).map_err(FrappeError::internal)?;
    let route = hooks
        .list("add_to_apps_screen")
        .iter()
        .filter_map(Json::as_object)
        .find(|a| a.get("name").and_then(Json::as_str) == Some(app_name))
        .and_then(|a| a.get("route"))
        .and_then(Json::as_str)
        .filter(|r| !r.is_empty())
        .map(str::to_owned);
    Ok(route.unwrap_or_else(|| "/apps".to_owned()))
}

/// `re.match(DESK_APP_PATTERN, route)` dengan `DESK_APP_PATTERN = r"^/desk(/.*)?$"`: `.` tidak melewati newline,
/// `$` juga cocok sebelum satu newline di akhir.
fn is_desk_route(route: &str) -> bool {
    let r = route.strip_suffix('\n').unwrap_or(route);
    r == "/desk"
        || r.strip_prefix("/desk/")
            .is_some_and(|rest| !rest.contains('\n'))
}

/// `apps.py:is_desk_apps(apps)`: semua `route` yang terisi berbentuk `/desk` atau `/desk/...`.
pub fn is_desk_apps(apps: &[Json]) -> bool {
    apps.iter().all(
        |a| match a.get("route").filter(|r| karat_core::pystr::truthy(r)) {
            Some(Json::String(r)) => is_desk_route(r),
            Some(_) => false,
            None => true,
        },
    )
}

/// `apps.py:get_default_path()`.
pub async fn get_default_path(ctx: &mut Ctx) -> FrappeResult<Option<String>> {
    let apps: Vec<Json> = get_apps(ctx)
        .await?
        .into_iter()
        .filter(|a| a.get("name").and_then(Json::as_str) != Some("frappe"))
        .collect();
    if apps.is_empty() {
        return Ok(None);
    }
    if let Some(app) = get_default_app(ctx).await? {
        return Ok(Some(get_route(ctx, &app).await?));
    }
    if apps.len() == 1 {
        let route = apps
            .first()
            .and_then(|a| a.get("route"))
            .filter(|r| karat_core::pystr::truthy(r))
            .and_then(Json::as_str)
            .unwrap_or("/desk");
        return Ok(Some(route.to_owned()));
    }
    Ok(Some(
        if is_desk_apps(&apps) {
            "/desk"
        } else {
            "/apps"
        }
        .to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rute_desk() {
        assert!(is_desk_route("/desk"));
        assert!(is_desk_route("/desk/build"));
        assert!(is_desk_route("/desk\n"));
        assert!(!is_desk_route("/desk/a\nb"));
        assert!(!is_desk_route("/desktop"));
        assert!(!is_desk_route("/apps"));
        assert!(is_desk_apps(&[
            json!({"route": "/desk/x"}),
            json!({"route": ""})
        ]));
        assert!(!is_desk_apps(&[
            json!({"route": "/desk"}),
            json!({"route": "/helpdesk"})
        ]));
        assert!(is_desk_apps(&[]));
    }

    #[test]
    fn entri_app() {
        let d = json!({"name": "x", "logo": "/l.svg", "title": "X", "route": "/x", "has_permission": "p"});
        assert_eq!(
            app_entry("x", d.as_object().unwrap_or(&Map::new())),
            json!({"name": "x", "logo": "/l.svg", "title": "X", "route": "/x", "setup_wizard_text": null})
        );
    }
}
