//! `boot.user` (boot.md §2.6): `utils/user.py:UserPermissions.load_user` and `user_info`
//! (`utils/__init__.py:add_user_info`). Roles, the 17 `can_*` lists (`build_permissions`), `doctype_ptype_map`, and
//! `user_permissions` come from `karat-perm` (FR-PERM, M2 S9).
//!
//! This is boot content, not permission enforcement: Desk's router and `frappe.model.can_*` read these lists (J5, J6).
//! Upstream uses `list(set(...))`, so the list order is not stable between processes; Karat uses the order of
//! first appearance (difftest compares them as sets, boot.md §5.4).

use super::defaults;
use super::query;
use indexmap::IndexMap;
use karat_core::{Ctx, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// `permissions.py:get_roles(user)` (`karat_perm::get_roles`): Administrator holds every `tabRole`; other users
/// `Has Role` without automatic roles, then `All`, `Guest`, and `Desk User` for a System User.
pub async fn get_roles(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<String>> {
    Ok(karat_perm::get_roles(ctx, user).await?.as_ref().clone())
}

/// `domain_settings.py:get_active_domains` (`karat_perm::boot::active_domains`).
pub async fn active_domains(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    karat_perm::boot::active_domains(ctx).await
}

/// `permission_type.py:get_doctype_ptype_map` (`karat_perm::rights::doctype_ptype_map`).
pub async fn doctype_ptype_map(ctx: &mut Ctx) -> FrappeResult<IndexMap<String, Vec<String>>> {
    Ok(karat_perm::rights::doctype_ptype_map(ctx)
        .await?
        .as_ref()
        .clone())
}

/// `UserPermissions.load_user()` (+ `default_workspace` and `onboarding_status`). `user_permissions` and
/// `impersonated_by` are added by `sessions.get` / the `extend_bootinfo` hook.
pub async fn load_user(ctx: &mut Ctx, user: &str) -> FrappeResult<Map<String, Json>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `creation`, `desk_theme`, `code_editor_type`, `document_follow_notify`, `email`, \
         `email_signature`, `first_name`, `language`, `last_name`, `mute_sounds`, \
         `show_absolute_datetime_in_timeline`, `send_me_a_copy`, `send_read_receipt`, `user_type`, \
         `onboarding_status`, `default_workspace` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user)],
    )
    .await?;
    let Some(row) = rows.into_iter().next() else {
        // `d.get(...)` on None: AttributeError in upstream.
        return Err(karat_core::FrappeError::new(
            karat_core::ExcType::AttributeError,
            "'NoneType' object has no attribute 'get'",
        ));
    };
    let mut d = query::row_json(&row);
    let roles = get_roles(ctx, user).await?;
    let perms = karat_perm::boot::build_permissions(ctx, user, &roles).await?;

    if let Some(Json::String(ws)) = d.get("default_workspace").cloned()
        && !ws.is_empty()
    {
        let found = query::rows_json(
            ctx,
            "SELECT `name`, `public`, `title` FROM `tabWorkspace` WHERE `name` = ?",
            &[Value::from(ws.as_str())],
        )
        .await?;
        let value = found.into_iter().next().map_or(Json::Null, Json::Object);
        d.insert("default_workspace".into(), value);
    }
    d.insert("name".into(), Json::String(user.to_owned()));
    let onboarding = match d.get("onboarding_status") {
        // frappe.parse_json: string -> json.loads.
        Some(Json::String(s)) => serde_json::from_str::<Json>(s).map_err(|e| {
            karat_core::FrappeError::new(
                karat_core::ExcType::ValueError,
                format!("onboarding_status is not JSON: {e}"),
            )
        })?,
        Some(other) => other.clone(),
        None => Json::Null,
    };
    d.insert("onboarding_status".into(), onboarding);
    d.insert(
        "roles".into(),
        Json::Array(roles.into_iter().map(Json::String).collect()),
    );
    d.insert(
        "defaults".into(),
        Json::Object(defaults::get_defaults(ctx, user).await?),
    );
    for (key, list) in perms.entries() {
        d.insert(
            key.into(),
            Json::Array(list.into_iter().map(Json::String).collect()),
        );
    }
    Ok(d)
}

/// `boot.get_user_info()` -> `utils/__init__.py:add_user_info(user, {})`.
pub async fn user_info(ctx: &mut Ctx, user: &str) -> FrappeResult<Map<String, Json>> {
    let rows = query::rows_json(
        ctx,
        "SELECT `full_name`, `user_image`, `name`, `email`, `time_zone` FROM `tabUser` WHERE `name` IN (?)",
        &[Value::from(user)],
    )
    .await?;
    let mut out = Map::new();
    for r in rows {
        let name = r.get("name").cloned().unwrap_or(Json::Null);
        let fullname = match r.get("full_name") {
            Some(v) if karat_core::pystr::truthy(v) => v.clone(),
            _ => name.clone(),
        };
        let mut info = Map::new();
        info.insert("fullname".into(), fullname);
        info.insert(
            "image".into(),
            r.get("user_image").cloned().unwrap_or(Json::Null),
        );
        info.insert("name".into(), name.clone());
        info.insert(
            "email".into(),
            r.get("email").cloned().unwrap_or(Json::Null),
        );
        info.insert(
            "time_zone".into(),
            r.get("time_zone").cloned().unwrap_or(Json::Null),
        );
        out.insert(query::json_text(&name), Json::Object(info));
    }
    Ok(out)
}

/// `user_permission.py:get_user_permissions(user)` for the `send_user_permissions` hook (`karat_perm`): Administrator
/// and Guest `{}` without a query; structure per DocType with nested set descendants marked by a bool (perm.md 2.6).
pub async fn user_permissions(ctx: &mut Ctx, user: &str) -> FrappeResult<Json> {
    Ok(karat_perm::get_user_permissions(ctx, user).await?.to_json())
}
