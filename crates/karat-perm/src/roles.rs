//! User roles (FR-PERM-7, docs/m2/perm.md 2.1): `permissions.py:get_roles`, `is_system_user`, `get_doctype_roles`,
//! `check_app_permission`, and `frappe/__init__.py:only_for`.

use crate::{ADMINISTRATOR, cache, sql};
use karat_core::{Ctx, DocMeta, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use sea_query::{Alias, Query};
use serde_json::Value as Json;
use std::sync::Arc;

/// `permissions.py:GUEST_ROLE`.
pub const GUEST_ROLE: &str = "Guest";
/// `permissions.py:ALL_USER_ROLE` (including Website Users).
pub const ALL_USER_ROLE: &str = "All";
/// `permissions.py:SYSTEM_USER_ROLE`.
pub const SYSTEM_USER_ROLE: &str = "Desk User";
/// `permissions.py:ADMIN_ROLE`.
pub const ADMIN_ROLE: &str = "Administrator";
/// `permissions.py:AUTOMATIC_ROLES`: given by user type; `Has Role` rows with these roles are ignored.
pub const AUTOMATIC_ROLES: [&str; 4] = [GUEST_ROLE, ALL_USER_ROLE, SYSTEM_USER_ROLE, ADMIN_ROLE];

/// `permissions.py:get_roles(user)`:
///
/// - empty or Guest: `["Guest"]`;
/// - Administrator: all `tabRole.name` (default `get_all` order, including disabled Roles);
/// - other users: `Has Role` (parenttype User) without automatic roles, in table order, then `All`, `Guest`, and
///   `Desk User` when `user_type == "System User"`.
///
/// Cache: per request ([`cache`]) and then the Redis hash `roles`, field `user`, as upstream
/// (`frappe.cache.hget("roles", user, get)`, M3-D14); a miss is read through a detached connection (M3-D5).
pub async fn get_roles(ctx: &mut Ctx, user: &str) -> FrappeResult<Arc<Vec<String>>> {
    if user.is_empty() || user == GUEST_ROLE {
        return Ok(Arc::new(vec![GUEST_ROLE.to_owned()]));
    }
    if let Some(r) = cache::read(ctx, |c| c.roles.get(user).cloned()) {
        return Ok(r);
    }
    if let Some(roles) = cache::shared_hget(ctx, "roles", user)
        .await
        .and_then(|j| roles_from_json(&j))
    {
        let roles = Arc::new(roles);
        let (key, value) = (user.to_owned(), roles.clone());
        cache::write(ctx, |c| {
            c.roles.insert(key, value);
        });
        return Ok(roles);
    }
    let roles = load_roles(ctx, user).await?;
    cache::shared_hset(
        ctx,
        "roles",
        user,
        &Json::Array(roles.iter().cloned().map(Json::String).collect()),
    )
    .await;
    // K-M5-31/K-M5-35 (user/role cache race, G2D-1 pattern): read again after the HSET ([`cache::needs_recheck`]).
    let roles = if cache::needs_recheck(ctx) {
        let again = reload_roles(ctx, user).await?;
        cache::refill_checked(ctx, "roles", user, roles, again).await
    } else {
        roles
    };
    let roles = Arc::new(roles);
    let key = user.to_owned();
    let value = roles.clone();
    cache::write(ctx, |c| {
        c.roles.insert(key, value);
    });
    Ok(roles)
}

/// The function `get` inside `permissions.py:get_roles`: Administrator all `tabRole.name`, other users Has Role
/// (without automatic roles) and then `All`, `Guest`, and `Desk User` for a System User. Through a detached connection
/// except with [`cache::bypass`].
async fn load_roles(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<String>> {
    let user_type = match user {
        ADMINISTRATOR => None,
        _ => user_type(ctx, user).await?,
    };
    roles_for_type(ctx, user, user_type).await
}

/// [`load_roles`] for the recheck: `user_type` is also read again from the DB, not the one recorded at the start of the
/// request (DEV-102).
async fn reload_roles(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<String>> {
    let user_type = match user {
        ADMINISTRATOR => None,
        _ => read_user_type(ctx, user).await?,
    };
    roles_for_type(ctx, user, user_type).await
}

async fn roles_for_type(
    ctx: &mut Ctx,
    user: &str,
    user_type: Option<String>,
) -> FrappeResult<Vec<String>> {
    if user == ADMINISTRATOR {
        let order = sql::default_order(ctx, "Role").await?;
        let mut stmt = Query::select()
            .column("name")
            .from(Alias::new("tabRole"))
            .to_owned();
        sql::order_by(&mut stmt, order);
        return sql::config_pluck_stmt(ctx, &stmt).await;
    }
    let mut roles = sql::config_pluck(
        ctx,
        "SELECT `role` FROM `tabHas Role` WHERE `parenttype` = 'User' AND `parent` = ? \
         AND `role` NOT IN ('Guest', 'All', 'Desk User', 'Administrator')",
        &[Value::from(user)],
    )
    .await?;
    roles.push(ALL_USER_ROLE.to_owned());
    roles.push(GUEST_ROLE.to_owned());
    if user_type.as_deref() == Some("System User") {
        roles.push(SYSTEM_USER_ROLE.to_owned());
    }
    Ok(roles)
}

/// Contents of Redis `roles` (array of strings); any other shape counts as a miss.
fn roles_from_json(j: &Json) -> Option<Vec<String>> {
    match j {
        Json::Array(items) => items
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect(),
        _ => None,
    }
}

/// `frappe.get_roles()` without an argument: roles of the session user.
pub async fn session_roles(ctx: &mut Ctx) -> FrappeResult<Arc<Vec<String>>> {
    let user = ctx.user.clone();
    get_roles(ctx, &user).await
}

/// `frappe.get_cached_value("User", user, "user_type")`.
pub async fn user_type(ctx: &mut Ctx, user: &str) -> FrappeResult<Option<String>> {
    if user == ctx.user && ctx.user_type.is_some() {
        return Ok(ctx.user_type.clone());
    }
    if let Some(t) = cache::read(ctx, |c| c.user_type.get(user).cloned()) {
        return Ok(t);
    }
    let t = read_user_type(ctx, user).await?;
    let key = user.to_owned();
    let value = t.clone();
    cache::write(ctx, |c| {
        c.user_type.insert(key, value);
    });
    Ok(t)
}

/// `tabUser.user_type` from the DB. `frappe.get_cached_value` uses the cache upstream, so through a detached connection
/// (M3-D5).
async fn read_user_type(ctx: &mut Ctx, user: &str) -> FrappeResult<Option<String>> {
    Ok(sql::config_pluck(
        ctx,
        "SELECT `user_type` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user)],
    )
    .await?
    .into_iter()
    .next())
}

/// `permissions.py:is_system_user(user)`.
pub async fn is_system_user(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    Ok(user_type(ctx, user).await?.as_deref() == Some("System User"))
}

/// `permissions.py:get_doctype_roles(doctype, access_type)`: roles from `meta.permissions` (after Custom DocPerm)
/// that have the right `access_type`, in row order, without a permlevel filter.
pub fn get_doctype_roles(meta: &DocMeta, access_type: &str) -> Vec<String> {
    meta.permissions
        .iter()
        .filter(|p| p.truthy(access_type))
        .filter_map(|p| p.get_str("role").map(str::to_owned))
        .collect()
}

/// `frappe/__init__.py:only_for(roles, message)`: Administrator (session) always passes; otherwise `PermissionError`
/// when there is no intersection with `frappe.get_roles()`. Without `message`: an exception without a message
/// (`raise PermissionError`); with `message`: `frappe.throw` with the title `Not Permitted`.
pub async fn only_for(ctx: &mut Ctx, roles: &[&str], message: bool) -> FrappeResult<()> {
    if ctx.user == ADMINISTRATOR {
        return Ok(());
    }
    let mine = session_roles(ctx).await?;
    if roles.iter().any(|r| mine.iter().any(|m| m == r)) {
        return Ok(());
    }
    if !message {
        return Err(FrappeError::new(ExcType::PermissionError, ""));
    }
    let list = roles
        .iter()
        .map(|r| crate::bold(r))
        .collect::<Vec<_>>()
        .join(", ");
    Err(ctx.throw_with(
        MsgPrint::new(format!("This action is only allowed for {list}"))
            .raise(ExcType::PermissionError)
            .title("Not Permitted")
            .indicator("red"),
    ))
}

/// `permissions.py:check_app_permission()`: the session user is a System User and has the role System Manager.
pub async fn check_app_permission(ctx: &mut Ctx) -> FrappeResult<bool> {
    let user = ctx.user.clone();
    let roles = get_roles(ctx, &user).await?;
    let is_system_manager = roles.iter().any(|r| r == "System Manager");
    Ok(is_system_user(ctx, &user).await? && is_system_manager)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_roles_match_upstream() {
        assert_eq!(
            AUTOMATIC_ROLES,
            ["Guest", "All", "Desk User", "Administrator"]
        );
    }

    #[test]
    fn roles_from_redis() {
        assert_eq!(
            roles_from_json(&serde_json::json!(["KT User", "All", "Guest"])),
            Some(vec!["KT User".to_owned(), "All".into(), "Guest".into()])
        );
        assert_eq!(roles_from_json(&serde_json::json!([])), Some(vec![]));
        assert_eq!(roles_from_json(&serde_json::json!(["a", 1])), None);
        assert_eq!(roles_from_json(&serde_json::json!({"a": 1})), None);
    }

    /// K-M5-31/K-M5-35 (user/role cache race, G2D-1 pattern) on a private DB (`KARAT_TEST_SITES`): filler B reads the
    /// roles before A commits (Has Role revoked) and only writes the HSET after A's after-commit clearing. The same
    /// steps as in [`get_roles`] (load, HSET, [`cache::needs_recheck`], load again, [`cache::refill_checked`]) run in
    /// that order: the Redis field is dropped and request B uses the new roles. Control without a change: the field
    /// stays. The test user is random; its field in the hash `roles` is dropped at the end (rule A9, K-M5-9).
    #[tokio::test]
    async fn redis_roles_content_rechecked_db() {
        use karat_core::{RequestHead, SystemClock};
        let Some(sites) = std::env::var("KARAT_TEST_SITES").ok() else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            RequestHead::for_test("GET", "/api/method/x", &[]),
            Arc::new(SystemClock),
            ss,
        );
        ctx.set_user(ADMINISTRATOR, Some("System User".into()));
        let tag = karat_core::random::generate_hash(8).unwrap();
        let user = format!("s17rc{tag}@example.com");
        let p = [Value::from(user.as_str())];
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabUser` (`name`, `email`, `first_name`, `enabled`, `user_type`, `creation`, `modified`) \
             VALUES (?, ?, 'S17 RC', 1, 'Website User', NOW(6), NOW(6))",
            &[p[0].clone(), p[0].clone()],
        )
        .await
        .unwrap();
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabHas Role` (`name`, `parent`, `parenttype`, `parentfield`, `role`, `idx`, `creation`, \
             `modified`) VALUES (?, ?, 'User', 'roles', 'KT User', 1, NOW(6), NOW(6))",
            &[Value::from(format!("{user}-r")), p[0].clone()],
        )
        .await
        .unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        let cached = |ctx: &Ctx, user: String| {
            let cache = ctx.site.cache.clone();
            async move { cache.hget::<Json>("roles", &user).await.unwrap() }
        };
        let to_json = |r: &[String]| Json::Array(r.iter().cloned().map(Json::String).collect());

        // B: load before A commits.
        cache::clear(&mut ctx);
        let first = load_roles(&mut ctx, &user).await.unwrap();
        assert_eq!(first, ["KT User", "All", "Guest"]);
        // A: revoke Has Role, commit, then the after-commit clearing (the field does not exist yet).
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabHas Role` WHERE `parent` = ?",
            &p,
        )
        .await
        .unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        ctx.site
            .cache
            .hdel("roles", &[user.as_str()])
            .await
            .unwrap();
        // B: HSET of the old value after A's clearing, then the recheck.
        cache::shared_hset(&ctx, "roles", &user, &to_json(&first)).await;
        // Without the recheck this value would survive without a TTL.
        assert_eq!(cached(&ctx, user.clone()).await, Some(to_json(&first)));
        assert!(cache::needs_recheck(&ctx));
        let again = load_roles(&mut ctx, &user).await.unwrap();
        let used = cache::refill_checked(&ctx, "roles", &user, first, again).await;
        assert_eq!(used, ["All", "Guest"]);
        assert_eq!(
            cached(&ctx, user.clone()).await,
            None,
            "stale value left behind in Redis"
        );

        // Control: without a change between the load and the second load, the field stays.
        let first = load_roles(&mut ctx, &user).await.unwrap();
        cache::shared_hset(&ctx, "roles", &user, &to_json(&first)).await;
        let again = load_roles(&mut ctx, &user).await.unwrap();
        let used = cache::refill_checked(&ctx, "roles", &user, first.clone(), again).await;
        assert_eq!(used, first);
        assert_eq!(cached(&ctx, user.clone()).await, Some(to_json(&first)));

        // Whole `get_roles`: miss -> fill -> hit.
        ctx.site
            .cache
            .hdel("roles", &[user.as_str()])
            .await
            .unwrap();
        cache::clear(&mut ctx);
        assert_eq!(*get_roles(&mut ctx, &user).await.unwrap(), ["All", "Guest"]);
        assert_eq!(
            cached(&ctx, user.clone()).await,
            Some(serde_json::json!(["All", "Guest"]))
        );

        // The `user_type` recorded at the start of the request (here "System User") is no longer valid in the DB: the
        // request uses the roles according to the DB and Redis does not store the old automatic roles (DEV-102).
        ctx.site
            .cache
            .hdel("roles", &[user.as_str()])
            .await
            .unwrap();
        ctx.set_user(&user, Some("System User".into()));
        cache::clear(&mut ctx);
        assert_eq!(
            load_roles(&mut ctx, &user).await.unwrap(),
            ["All", "Guest", "Desk User"]
        );
        assert_eq!(*get_roles(&mut ctx, &user).await.unwrap(), ["All", "Guest"]);
        assert_eq!(cached(&ctx, user.clone()).await, None);
        ctx.set_user(ADMINISTRATOR, Some("System User".into()));
        cache::clear(&mut ctx);

        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabHas Role` WHERE `parent` = ?",
            &p,
        )
        .await
        .unwrap();
        karat_db::execute(&mut ctx.db, "DELETE FROM `tabUser` WHERE `name` = ?", &p)
            .await
            .unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        ctx.site
            .cache
            .hdel("roles", &[user.as_str()])
            .await
            .unwrap();
    }

    #[test]
    fn doctype_roles_without_permlevel_filter() {
        use indexmap::IndexMap;
        use karat_core::MetaRow;
        let row = |role: &str, read: i64, pl: i64| {
            let mut v = IndexMap::new();
            v.insert("role".to_owned(), Value::from(role));
            v.insert("read".to_owned(), Value::Int(read));
            v.insert("permlevel".to_owned(), Value::Int(pl));
            MetaRow::new("DocPerm", v)
        };
        let mut meta = DocMeta::new("ToDo");
        meta.permissions = vec![
            row("All", 1, 0),
            row("System Manager", 0, 0),
            row("X", 1, 1),
        ];
        assert_eq!(get_doctype_roles(&meta, "read"), vec!["All", "X"]);
        assert!(get_doctype_roles(&meta, "").is_empty());
    }
}
