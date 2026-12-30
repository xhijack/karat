//! The apps in the apps screen and the Studio Apps on the desktop, boot read path (FR-DESK-6; docs/m4/boot.md 2.5
//! items 9-10, plan M4 S6b N4).
//!
//! Upstream: `boot.py:get_app_data` and `studio/doctype/studio_app/studio_app.py:get_desktop_apps`.
//!
//! The `has_permission` of `add_to_apps_screen` is called through `frappe.get_attr(path)()`: a port of
//! `frappe.permissions.check_app_permission` or a Rust app function ([`karat_auth::apps::call_app_permission`]);
//! the path of a Python app is answered with D-4 (`STUB S-BOOT-28`).

use karat_core::{Ctx, FrappeError, FrappeResult};
use serde_json::{Map, Value as Json, json};

use super::NavCtx;
use super::dock::{DEFAULT_APP_SEQUENCE_ID, DockCtx};
use super::workspaces::json_truthy;

/// Start of the D-4 message for `has_permission` of other apps.
pub const D4_APP_PERMISSION: &str = "app_data: has_permission add_to_apps_screen";

/// `frappe.get_attr(has_permission)()`.
async fn has_app_permission(ctx: &mut Ctx, path: &str) -> FrappeResult<bool> {
    match karat_auth::apps::call_app_permission(ctx, path).await? {
        Some(allowed) => Ok(allowed),
        // STUB S-BOOT-28: `has_permission` of a Python app.
        None => Err(ctx.not_implemented(format!("{D4_APP_PERMISSION} {path}"))),
    }
}

/// `frappe.get_hooks(hook, app_name=app)` as a list (default `[]`).
fn hook_list(app: &str, hook: &str) -> FrappeResult<Vec<Json>> {
    let hooks = karat_sdk::hooks::app_hooks(app).map_err(FrappeError::internal)?;
    Ok(hooks.list(hook).to_vec())
}

/// `(get_hooks(hook, app_name=app) or [None])[0]` with Python truthiness.
pub(super) fn first_hook(app: &str, hook: &str) -> FrappeResult<Json> {
    Ok(hook_list(app, hook)?
        .into_iter()
        .next()
        .unwrap_or(Json::Null))
}

/// `a or b`: `a` if truthy, otherwise `b`.
fn or(a: Json, b: impl FnOnce() -> FrappeResult<Json>) -> FrappeResult<Json> {
    if json_truthy(Some(&a)) { Ok(a) } else { b() }
}

/// `boot.py:get_app_data()`: one entry per installed app, in `installed_apps` order.
pub async fn get_app_data(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    dock: &mut DockCtx,
) -> FrappeResult<Vec<Json>> {
    let rail_host = dock.mounted_apps(ctx).await?;
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let mut out = Vec::with_capacity(installed.len());
    for app_name in installed.iter() {
        let apps = hook_list(app_name, "add_to_apps_screen")?;
        let app_info: Map<String, Json> = apps
            .first()
            .and_then(Json::as_object)
            .cloned()
            .unwrap_or_default();
        let get = |k: &str| app_info.get(k).cloned().unwrap_or(Json::Null);
        let sequence_id = or(get("sequence_id"), || Ok(json!(DEFAULT_APP_SEQUENCE_ID)))?;
        let name = or(get("name"), || Ok(json!(app_name)))?;
        if !apps.is_empty() {
            let has_permission = get("has_permission");
            if json_truthy(Some(&has_permission)) {
                let path = match &has_permission {
                    Json::String(s) => s.clone(),
                    other => other.to_string(),
                };
                if !has_app_permission(ctx, &path).await? {
                    let title = or(get("title"), || {
                        or(first_hook(app_name, "app_title")?, || Ok(json!(app_name)))
                    })?;
                    let logo = or(get("logo"), || {
                        or(Json::Array(hook_list(app_name, "app_logo_url")?), || {
                            Ok(Json::Array(hook_list("frappe", "app_logo_url")?))
                        })
                    })?;
                    out.push(json!({
                        "on_apps_screen": false,
                        "sequence_id": sequence_id,
                        "app_name": name,
                        "app_title": title,
                        "app_route": "",
                        "desk_route": "",
                        "app_logo_url": logo,
                        "dock": [],
                    }));
                    continue;
                }
            }
        }
        let entries = dock.get_app_entry_set(ctx, nav, app_name).await?;
        let title = or(get("title"), || {
            or(
                or(first_hook(app_name, "app_title")?, || Ok(json!("")))?,
                || Ok(json!(app_name)),
            )
        })?;
        let route = or(get("route"), || {
            or(first_hook(app_name, "app_home")?, || Ok(json!("")))
        })?;
        let desk_route = or(get("desk_route"), || Ok(json!("")))?;
        let logo = or(get("logo"), || {
            or(Json::Array(hook_list(app_name, "app_logo_url")?), || {
                Ok(Json::Null)
            })
        })?;
        out.push(json!({
            "on_apps_screen": !apps.is_empty() && !rail_host.contains_key(app_name),
            "sequence_id": sequence_id,
            "app_name": name,
            "app_title": title,
            "app_route": route,
            "desk_route": desk_route,
            "app_logo_url": logo,
            "dock": entries.into_iter().map(Json::Object).collect::<Vec<_>>(),
        }));
    }
    Ok(out)
}

/// `studio_app.py:get_desktop_apps()`: Studio Apps with a published page that are shown on the desktop.
pub async fn studio_apps(ctx: &mut Ctx) -> FrappeResult<Vec<Json>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT DISTINCT `tabStudio App`.`name`, `tabStudio App`.`app_title`, `tabStudio App`.`route`, \
         `tabStudio App`.`favicon` FROM `tabStudio App` JOIN `tabStudio Page` \
         ON `tabStudio Page`.`studio_app` = `tabStudio App`.`name` \
         WHERE `tabStudio Page`.`published` = 1 AND `tabStudio App`.`show_on_desktop` = 1 \
         ORDER BY `tabStudio App`.`app_title`",
        &[],
    )
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            let mut m = Map::new();
            for k in ["name", "app_title", "route", "favicon"] {
                m.insert(k.into(), r.get(k).map_or(Json::Null, |v| v.to_json()));
            }
            Json::Object(m)
        })
        .collect())
}
