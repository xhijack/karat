//! `home_page` di body login: `auth.py:LoginManager.set_user_info`, `website/utils.py:get_home_page`,
//! `get_role_home_page`, `get_home_page_via_hooks`, `apps.py:get_default_app`/`get_default_path`.
//!
//! Rantai dibaca dari DB. Cabang yang belum di-port dijawab D-4 (fail-closed), bukan ditebak:
//! `default_app` terisi, `default_workspace` terisi, hook app selain frappe dan karat_fixtures (manifest hooks
//! D-12 belum ada), dan Website User selain Guest.

use crate::session::Session;
use crate::user::UserInfo;
use karat_core::{Ctx, FrappeError, FrappeResult, GUEST, Value};

/// App yang hook-nya diketahui tidak mendefinisikan `home_page`, `website_user_home_page`,
/// `get_website_user_home_page`, `role_home_page`, maupun `add_to_apps_screen` yang relevan.
const KNOWN_APPS: [&str; 2] = ["frappe", "karat_fixtures"];

/// `home_page` untuk System User saat login (`set_user_info`, cabang selain Website User).
pub async fn system_user_home_page(ctx: &mut Ctx, info: &UserInfo) -> FrappeResult<String> {
    let default_app = info
        .default_app
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            ctx.system_settings
                .get_str("default_app")
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        });
    if default_app.is_some() {
        // STUB S-AUTH-05: get_default_path() (hook add_to_apps_screen) belum di-port.
        return Err(ctx.not_implemented("home_page dengan default_app"));
    }
    let home = get_home_page(ctx, info).await?;
    Ok(if home.is_empty() {
        "/desk".to_owned()
    } else {
        home
    })
}

/// `home_page` untuk Website User: `get_default_path() or "/" + get_home_page()`. Hanya Guest (logout) yang
/// didukung di M1.
pub async fn website_user_home_page(ctx: &mut Ctx, info: &UserInfo) -> FrappeResult<String> {
    if info.name != GUEST {
        // STUB S-AUTH-05: login Website User (is_portal_user, get_portal_roles, get_apps) belum di-port.
        return Err(ctx.not_implemented("login Website User"));
    }
    ensure_known_apps(ctx, "get_default_path").await?;
    // get_default_path(): tanpa app selain frappe yang punya add_to_apps_screen, hasilnya None.
    Ok(format!("/{}", get_home_page(ctx, info).await?))
}

/// `website/utils.py:get_home_page` (tanpa cache Redis `home_page`).
async fn get_home_page(ctx: &mut Ctx, info: &UserInfo) -> FrappeResult<String> {
    let is_guest = ctx.is_guest();
    let mut home: Option<String> = None;
    if !is_guest {
        home = role_home_page(ctx).await?;
        if home.is_none() {
            home = single_value(ctx, "Portal Settings", "default_portal_home").await?;
        }
    }
    if home.is_none() {
        ensure_known_apps(ctx, "get_home_page_via_hooks").await?;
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
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    if home == "me" && session_user_type.as_deref() == Some("System User") {
        home = "desk".to_owned();
    }
    if home == "me" && session_user_type.as_deref() == Some("Website User") {
        // STUB S-AUTH-05: is_portal_user() butuh peran portal (Portal Settings menu).
        return Err(ctx.not_implemented("home_page portal"));
    }
    if info
        .default_workspace
        .as_deref()
        .is_some_and(|s| !s.is_empty())
    {
        // STUB S-AUTH-05: get_url_to_workspace belum di-port.
        return Err(ctx.not_implemented("home_page dengan default_workspace"));
    }
    Ok(home)
}

/// `get_role_home_page()`: `frappe.db.get_values("Role", frappe.get_roles(), "home_page", pluck=True)` lalu nilai
/// non-`None` pertama. Filter list memakai urutan default meta Role (`ORDER BY creation DESC`, `role.json`
/// `sort_field`/`sort_order`, `database.py:get_values` -> `query.py:_apply_default_order_by`); nilai `""` tetap
/// terpilih lalu dianggap kosong oleh pemanggil (`if not home_page`), seperti upstream.
async fn role_home_page(ctx: &mut Ctx) -> FrappeResult<Option<String>> {
    let user = ctx.user.clone();
    let rows = if user == "Administrator" {
        // get_roles("Administrator") = semua Role.
        karat_db::sql(
            &mut ctx.db,
            "select `home_page` from `tabRole` where `home_page` is not null \
             order by `creation` desc limit 1",
            &[],
        )
        .await?
    } else {
        // Has Role milik user (tanpa peran otomatis) + All, Guest, dan Desk User untuk System User.
        let system = ctx.is_system_user();
        karat_db::sql(
            &mut ctx.db,
            "select `home_page` from `tabRole` where `home_page` is not null and (\
             `name` in (select `role` from `tabHas Role` where `parenttype` = 'User' and `parent` = ? \
             and `role` not in ('Guest', 'All', 'Desk User', 'Administrator')) \
             or `name` in ('All', 'Guest') or (? = 1 and `name` = 'Desk User')) \
             order by `creation` desc limit 1",
            &[Value::Str(user), Value::Int(i64::from(system))],
        )
        .await?
    };
    Ok(rows
        .into_iter()
        .next()
        .and_then(|r| match r.get("home_page") {
            Some(Value::Str(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        }))
}

/// `frappe.db.get_single_value(doctype, field)` (cache Single per site, S-HTTP-14); kosong -> None.
async fn single_value(ctx: &mut Ctx, doctype: &str, field: &str) -> FrappeResult<Option<String>> {
    let doc = karat_db::singles::get(&ctx.site, &mut ctx.db, doctype).await?;
    Ok(doc
        .get_str(field)
        .filter(|s| !s.is_empty())
        .map(str::to_owned))
}

/// Hook home page/apps hanya diketahui untuk app fixture; app lain menjawab D-4.
async fn ensure_known_apps(ctx: &mut Ctx, what: &str) -> FrappeResult<()> {
    let apps = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    if let Some(app) = apps.iter().find(|a| !KNOWN_APPS.contains(&a.as_str())) {
        // STUB S-AUTH-05: manifest hooks (D-12) belum ada untuk app ini.
        return Err(not_known(ctx, what, app));
    }
    Ok(())
}

fn not_known(ctx: &mut Ctx, what: &str, app: &str) -> FrappeError {
    ctx.not_implemented(format!("{what} untuk hooks app {app}"))
}
