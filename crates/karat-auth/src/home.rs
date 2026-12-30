//! `home_page` (FR-AUTH-1; docs/m2/auth.md 2.6): `auth.py:LoginManager.set_user_info`,
//! `website/utils.py:get_home_page`, `get_role_home_page`, `get_home_page_via_hooks`,
//! `get_role_home_page_via_hooks`, `utils/user.py:UserPermissions.load_user_default_workspace`, `is_portal_user`,
//! `get_portal_roles`, `utils/data.py:get_url_to_workspace`, and `apps.py:get_default_app`/`get_default_path`.
//!
//! `get_home_page` is cached in the Redis hash `home_page` per `frappe.session.user` (`frappe.cache.hget("home_page",
//! user, generator)`); login clears it through `clear_user_cache`, so the login value is always fresh.

use crate::apps;
use crate::session::Session;
use crate::user::UserInfo;
use karat_core::{Ctx, FrappeResult, Value};
use serde_json::Value as Json;

/// Hash Redis cache `get_home_page`.
pub const HOME_PAGE_HASH: &str = "home_page";

/// `home_page` in the login body for a System User (`set_user_info`, the branch other than Website User).
pub async fn system_user_home_page(ctx: &mut Ctx, _info: &UserInfo) -> FrappeResult<String> {
    let mut home: Option<String> = None;
    if apps::get_default_app(ctx).await?.is_some()
        && !(get_role_home_page(ctx)
            .await?
            .is_some_and(|s| !s.is_empty())
            || get_role_home_page_via_hooks(ctx)
                .await?
                .is_some_and(|s| !s.is_empty())
            || load_user_default_workspace(ctx).await?.is_some())
    {
        home = apps::get_default_path(ctx).await?;
    }
    if let Some(h) = home.filter(|h| !h.is_empty()) {
        return Ok(h);
    }
    let h = get_home_page(ctx).await?;
    Ok(if h.is_empty() { "/desk".to_owned() } else { h })
}

/// `home_page` for a Website User: `get_default_path() or "/" + get_home_page()`.
pub async fn website_user_home_page(ctx: &mut Ctx, _info: &UserInfo) -> FrappeResult<String> {
    if let Some(p) = apps::get_default_path(ctx).await?.filter(|p| !p.is_empty()) {
        return Ok(p);
    }
    Ok(format!("/{}", get_home_page(ctx).await?))
}

/// `website/utils.py:get_home_page()` for `frappe.session.user` (Redis cache `home_page`).
pub async fn get_home_page(ctx: &mut Ctx) -> FrappeResult<String> {
    let user = ctx.user.clone();
    if let Some(cached) = ctx.site.cache.hget::<String>(HOME_PAGE_HASH, &user).await? {
        return Ok(cached);
    }
    let home = compute_home_page(ctx).await?;
    ctx.site.cache.hset(HOME_PAGE_HASH, &user, &home).await?;
    Ok(home)
}

/// `_get_home_page()`.
async fn compute_home_page(ctx: &mut Ctx) -> FrappeResult<String> {
    let is_guest = ctx.is_guest();
    let mut home: Option<String> = None;
    if !is_guest {
        home = get_role_home_page(ctx).await?.filter(|s| !s.is_empty());
        if home.is_none() {
            home = single_value(ctx, "Portal Settings", "default_portal_home").await?;
        }
    }
    if home.is_none() {
        home = get_home_page_via_hooks(ctx)
            .await?
            .filter(|s| !s.is_empty());
    }
    if home.is_none() {
        home = single_value(ctx, "Website Settings", "home_page").await?;
    }
    let home = home.unwrap_or_else(|| if is_guest { "login" } else { "me" }.to_owned());
    let mut home = home.trim_matches('/').to_owned();
    let session_user_type = ctx
        .ext
        .get::<Session>()
        .and_then(|s| s.data.get("user_type"))
        .and_then(Json::as_str)
        .map(str::to_owned);
    if home == "me" && session_user_type.as_deref() == Some("System User") {
        home = "desk".to_owned();
    }
    if home == "me" && is_portal_user(ctx, session_user_type.as_deref()).await? {
        home = "portal".to_owned();
    }
    // frappe.get_user().load_user().default_workspace
    if let Some((name, public)) = load_user_default_workspace(ctx).await? {
        return Ok(get_url_to_workspace(&name, public));
    }
    Ok(home)
}

/// `get_role_home_page()`: `frappe.db.get_values("Role", frappe.get_roles(), "home_page", pluck=True)` (default Role
/// order `creation DESC`), then the first value that is not `None` (`""` is still picked; the caller
/// treats it as empty).
pub async fn get_role_home_page(ctx: &mut Ctx) -> FrappeResult<Option<String>> {
    let roles = karat_perm::roles::session_roles(ctx).await?;
    if roles.is_empty() {
        return Ok(None);
    }
    let placeholders = vec!["?"; roles.len()].join(", ");
    let sql = format!(
        "select `home_page` from `tabRole` where `name` in ({placeholders}) order by `creation` desc"
    );
    let params: Vec<Value> = roles.iter().map(|r| Value::from(r.as_str())).collect();
    let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
    Ok(rows.into_iter().find_map(|r| match r.get("home_page") {
        Some(Value::Str(s)) => Some(s.clone()),
        _ => None,
    }))
}

/// `get_role_home_page_via_hooks()`: the `role_home_page` hook (dict role -> list of paths), session roles in order.
pub async fn get_role_home_page_via_hooks(ctx: &mut Ctx) -> FrappeResult<Option<String>> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    let Some(map) = hooks.dict("role_home_page").filter(|m| !m.is_empty()) else {
        return Ok(None);
    };
    let map = map.clone();
    let roles = karat_perm::roles::session_roles(ctx).await?;
    for role in roles.iter() {
        if let Some(v) = map.get(role) {
            return Ok(last_str(v));
        }
    }
    Ok(None)
}

/// `hooks[x][-1]`: the last element of the list (or the scalar value).
fn last_str(v: &Json) -> Option<String> {
    match v {
        Json::Array(items) => items.last().and_then(Json::as_str).map(str::to_owned),
        Json::String(s) => Some(s.clone()),
        _ => None,
    }
}

/// D-4 precheck of [`get_home_page`] without side effects (K-M5-63 b, K-M5-70): the `get_website_user_home_page` hook
/// (STUB S-AUTH-14), with the same message as [`get_home_page_via_hooks`]. Broader than the real path (no condition on
/// role home page, Portal Settings, and cache), so a D-4 that could fall after a mid-request commit (`set_user_info`,
/// `update_password`) falls here first.
pub async fn hooks_d4_precheck(ctx: &mut Ctx) -> FrappeResult<()> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    if let Some(path) = hooks.strs("get_website_user_home_page").last() {
        // STUB S-AUTH-14: same as [`get_home_page_via_hooks`].
        return Err(ctx.not_implemented(format!("hook get_website_user_home_page {path}")));
    }
    Ok(())
}

/// `get_home_page_via_hooks()`.
async fn get_home_page_via_hooks(ctx: &mut Ctx) -> FrappeResult<Option<String>> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    let mut home: Option<String> = None;
    if let Some(path) = hooks.strs("get_website_user_home_page").last() {
        // STUB S-AUTH-14: the get_website_user_home_page hook (a callable of another app) has no Rust port yet.
        return Err(ctx.not_implemented(format!("hook get_website_user_home_page {path}")));
    } else if let Some(h) = hooks.strs("website_user_home_page").last() {
        home = Some((*h).to_owned());
    }
    if home.as_deref().is_none_or(str::is_empty) {
        home = get_role_home_page_via_hooks(ctx).await?;
    }
    if home.as_deref().is_none_or(str::is_empty) {
        let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
        home = hooks.strs("home_page").last().map(|s| (*s).to_owned());
    }
    Ok(home
        .filter(|h| !h.is_empty())
        .map(|h| h.trim_matches('/').to_owned()))
}

/// `utils/user.py:is_portal_user()`: a Website User that has one of the roles of the Portal Settings menu.
async fn is_portal_user(ctx: &mut Ctx, session_user_type: Option<&str>) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `role` from `tabPortal Menu Item` where `parent` = 'Portal Settings' \
         and `parenttype` = 'Portal Settings' and `parentfield` = 'menu' order by `idx`",
        &[],
    )
    .await?;
    let portal_roles: Vec<String> = rows
        .into_iter()
        .filter_map(|r| match r.get("role") {
            Some(Value::Str(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        })
        .collect();
    if session_user_type != Some("Website User") {
        return Ok(false);
    }
    let roles = karat_perm::roles::session_roles(ctx).await?;
    Ok(roles.iter().any(|r| portal_roles.contains(r)))
}

/// `UserPermissions.load_user_default_workspace()` / `load_user().default_workspace`: the `(name, public)` of an
/// existing Workspace, None if empty or if the Workspace does not exist (`DoesNotExistError` is swallowed).
pub async fn load_user_default_workspace(ctx: &mut Ctx) -> FrappeResult<Option<(String, bool)>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `default_workspace` from `tabUser` where `name` = ? limit 1",
        &[Value::from(ctx.user.as_str())],
    )
    .await?;
    let Some(ws) = rows
        .into_iter()
        .next()
        .and_then(|r| match r.get("default_workspace") {
            Some(Value::Str(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        })
    else {
        return Ok(None);
    };
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name`, `public` from `tabWorkspace` where `name` = ? limit 1",
        &[Value::Str(ws)],
    )
    .await?;
    Ok(rows.into_iter().next().map(|r| {
        let name = match r.get("name") {
            Some(Value::Str(s)) => s.clone(),
            _ => String::new(),
        };
        let public = r
            .get("public")
            .and_then(Value::as_i64)
            .is_some_and(|v| v != 0);
        (name, public)
    }))
}

/// `utils/data.py:get_url_to_workspace(workspace, is_public)` with `desk/utils.py:slug`.
pub fn get_url_to_workspace(workspace: &str, is_public: bool) -> String {
    let prefix = if is_public {
        "/desk/"
    } else {
        "/desk/private/"
    };
    format!("{prefix}{}", workspace.to_lowercase().replace(' ', "-"))
}

/// `frappe.db.get_single_value(doctype, field)` (per-site Single cache); empty -> None.
async fn single_value(ctx: &mut Ctx, doctype: &str, field: &str) -> FrappeResult<Option<String>> {
    let doc = karat_db::singles::get(&ctx.site, &mut ctx.db, doctype).await?;
    Ok(doc
        .get_str(field)
        .filter(|s| !s.is_empty())
        .map(str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn url_workspace() {
        assert_eq!(get_url_to_workspace("Build", true), "/desk/build");
        assert_eq!(
            get_url_to_workspace("My Space", false),
            "/desk/private/my-space"
        );
    }

    #[test]
    fn last_hook_element() {
        assert_eq!(last_str(&json!(["a", "b"])), Some("b".to_owned()));
        assert_eq!(last_str(&json!("x")), Some("x".to_owned()));
        assert_eq!(last_str(&json!([])), None);
    }
}
