//! Role user (FR-PERM-7, docs/m2/perm.md 2.1): `permissions.py:get_roles`, `is_system_user`, `get_doctype_roles`,
//! `check_app_permission`, dan `frappe/__init__.py:only_for`.

use crate::{ADMINISTRATOR, cache, sql};
use karat_core::{Ctx, DocMeta, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use sea_query::{Alias, Query};
use serde_json::Value as Json;
use std::sync::Arc;

/// `permissions.py:GUEST_ROLE`.
pub const GUEST_ROLE: &str = "Guest";
/// `permissions.py:ALL_USER_ROLE` (termasuk Website User).
pub const ALL_USER_ROLE: &str = "All";
/// `permissions.py:SYSTEM_USER_ROLE`.
pub const SYSTEM_USER_ROLE: &str = "Desk User";
/// `permissions.py:ADMIN_ROLE`.
pub const ADMIN_ROLE: &str = "Administrator";
/// `permissions.py:AUTOMATIC_ROLES`: diberikan menurut jenis user, baris `Has Role` berisi role ini diabaikan.
pub const AUTOMATIC_ROLES: [&str; 4] = [GUEST_ROLE, ALL_USER_ROLE, SYSTEM_USER_ROLE, ADMIN_ROLE];

/// `permissions.py:get_roles(user)`:
///
/// - kosong atau Guest: `["Guest"]`;
/// - Administrator: semua `tabRole.name` (urutan default `get_all`, termasuk Role nonaktif);
/// - user lain: `Has Role` (parenttype User) tanpa role otomatis, urutan tabel, lalu `All`, `Guest`, dan
///   `Desk User` bila `user_type == "System User"`.
///
/// Cache: per request ([`cache`]) lalu Redis hash `roles` field `user` seperti upstream (`frappe.cache.hget("roles",
/// user, get)`, M3-D14); miss dibaca lewat koneksi lepas (M3-D5).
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
    // K-M5-31/K-M5-35 (race cache user/role, pola G2D-1): baca ulang sesudah HSET ([`cache::needs_recheck`]).
    let roles = if cache::needs_recheck(ctx) {
        let again = load_roles(ctx, user).await?;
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

/// Fungsi `get` di dalam `permissions.py:get_roles`: Administrator semua `tabRole.name`, user lain Has Role (tanpa role
/// otomatis) lalu `All`, `Guest`, dan `Desk User` untuk System User. Lewat koneksi lepas kecuali [`cache::bypass`].
async fn load_roles(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<String>> {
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
    if is_system_user(ctx, user).await? {
        roles.push(SYSTEM_USER_ROLE.to_owned());
    }
    Ok(roles)
}

/// Isi Redis `roles` (array string); bentuk lain dianggap miss.
fn roles_from_json(j: &Json) -> Option<Vec<String>> {
    match j {
        Json::Array(items) => items
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect(),
        _ => None,
    }
}

/// `frappe.get_roles()` tanpa argumen: role session user.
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
    // `frappe.get_cached_value("User", user, "user_type")`: data cache upstream, jadi lewat koneksi lepas (M3-D5).
    let t = sql::config_pluck(
        ctx,
        "SELECT `user_type` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user)],
    )
    .await?
    .into_iter()
    .next();
    let key = user.to_owned();
    let value = t.clone();
    cache::write(ctx, |c| {
        c.user_type.insert(key, value);
    });
    Ok(t)
}

/// `permissions.py:is_system_user(user)`.
pub async fn is_system_user(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    Ok(user_type(ctx, user).await?.as_deref() == Some("System User"))
}

/// `permissions.py:get_doctype_roles(doctype, access_type)`: role dari `meta.permissions` (sesudah Custom DocPerm)
/// yang punya hak `access_type`, urutan baris, tanpa saringan permlevel.
pub fn get_doctype_roles(meta: &DocMeta, access_type: &str) -> Vec<String> {
    meta.permissions
        .iter()
        .filter(|p| p.truthy(access_type))
        .filter_map(|p| p.get_str("role").map(str::to_owned))
        .collect()
}

/// `frappe/__init__.py:only_for(roles, message)`: Administrator (session) selalu lolos; selain itu
/// `PermissionError` bila tidak ada irisan dengan `frappe.get_roles()`. Tanpa `message`: exception tanpa pesan
/// (`raise PermissionError`); dengan `message`: `frappe.throw` berjudul `Not Permitted`.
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

/// `permissions.py:check_app_permission()`: session user System User dan punya role System Manager.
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
    fn role_otomatis_sesuai_upstream() {
        assert_eq!(
            AUTOMATIC_ROLES,
            ["Guest", "All", "Desk User", "Administrator"]
        );
    }

    #[test]
    fn roles_dari_redis() {
        assert_eq!(
            roles_from_json(&serde_json::json!(["KT User", "All", "Guest"])),
            Some(vec!["KT User".to_owned(), "All".into(), "Guest".into()])
        );
        assert_eq!(roles_from_json(&serde_json::json!([])), Some(vec![]));
        assert_eq!(roles_from_json(&serde_json::json!(["a", 1])), None);
        assert_eq!(roles_from_json(&serde_json::json!({"a": 1})), None);
    }

    /// K-M5-31/K-M5-35 (race cache user/role, pola G2D-1) atas DB pribadi (`KARAT_TEST_SITES`): pengisi B membaca role
    /// sebelum commit A (Has Role dicabut) lalu baru menulis HSET sesudah pembuangan sesudah-commit A. Langkah yang
    /// sama dengan [`get_roles`] (muat, HSET, [`cache::needs_recheck`], muat ulang, [`cache::refill_checked`]) dijalankan
    /// dengan urutan itu: field Redis dibuang dan request B memakai role baru. Kontrol tanpa perubahan: field tetap.
    /// User uji acak; field-nya di hash `roles` dibuang di akhir (aturan A9, K-M5-9).
    #[tokio::test]
    async fn isi_redis_roles_diperiksa_ulang_db() {
        use karat_core::{RequestHead, SystemClock};
        let Some(sites) = std::env::var("KARAT_TEST_SITES").ok() else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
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

        // B: muat sebelum commit A.
        cache::clear(&mut ctx);
        let first = load_roles(&mut ctx, &user).await.unwrap();
        assert_eq!(first, ["KT User", "All", "Guest"]);
        // A: cabut Has Role, commit, lalu pembuangan sesudah commit (field belum ada).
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
        // B: HSET nilai lama sesudah pembuangan A, lalu pemeriksaan ulang.
        cache::shared_hset(&ctx, "roles", &user, &to_json(&first)).await;
        // Tanpa pemeriksaan ulang nilai ini bertahan tanpa TTL.
        assert_eq!(cached(&ctx, user.clone()).await, Some(to_json(&first)));
        assert!(cache::needs_recheck(&ctx));
        let again = load_roles(&mut ctx, &user).await.unwrap();
        let used = cache::refill_checked(&ctx, "roles", &user, first, again).await;
        assert_eq!(used, ["All", "Guest"]);
        assert_eq!(
            cached(&ctx, user.clone()).await,
            None,
            "nilai basi tertinggal di Redis"
        );

        // Kontrol: tanpa perubahan di antara muat dan muat ulang, field tetap.
        let first = load_roles(&mut ctx, &user).await.unwrap();
        cache::shared_hset(&ctx, "roles", &user, &to_json(&first)).await;
        let again = load_roles(&mut ctx, &user).await.unwrap();
        let used = cache::refill_checked(&ctx, "roles", &user, first.clone(), again).await;
        assert_eq!(used, first);
        assert_eq!(cached(&ctx, user.clone()).await, Some(to_json(&first)));

        // `get_roles` utuh: miss -> isi -> hit.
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
    fn doctype_roles_tanpa_saringan_permlevel() {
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
