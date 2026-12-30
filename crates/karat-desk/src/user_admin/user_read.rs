//! Read methods of the modules `frappe/core/doctype/user/user.py` and `frappe/apps.py` (M5 S15, FR-DESK-9,
//! docs/m5/users.md 1.1 and 2.1): called by the User form (`user.js` `before_load`/`refresh`), the RoleEditor
//! (`roles_editor.js`), and the My Settings dialog.
//!
//! | Method | Upstream |
//! | --- | --- |
//! | `get_timezones` | `user.py:get_timezones` 1075-1084 (generated `pytz.common_timezones` data) |
//! | `get_all_roles` | `user.py:get_all_roles` 1087-1108 |
//! | `get_current_user_roles` | `user.py:get_current_user_roles` 1111-1118 |
//! | `get_perm_info` | `user.py:get_perm_info` 1121-1126 (U5 K5) |
//! | `has_email_account` | `user.py:has_email_account` 1224-1226 |
//! | `get_email_awaiting` | `user.py:get_email_awaiting` 1229-1238 |
//! | `get_module_profile` | `user.py:get_module_profile` 1619-1623 |
//! | `frappe.apps.get_apps` | `apps.py:get_apps` 36-73 (port in `karat_auth::apps::get_apps`) |
//! | `frappe.apps.get_incomplete_setup_route` | `apps.py:get_incomplete_setup_route` 128-145 (port in `karat_auth::apps`) |

use crate::boot::query::row_json;
use crate::rest::{self, DocTarget};
use karat_core::{BoxFuture, Ctx, FrappeResult, Value};
use karat_db::query::{ExecuteArgs, run_list};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use karat_perm::check::HasPerm;
use serde_json::{Map, Value as Json, json};

/// The path prefix of the `user.py` module's methods.
const USER_PY: &str = "frappe.core.doctype.user.user";

/// `sorted(pytz.common_timezones)` from pytz of the oracle image (`oracle/scripts/gen_common_timezones.py`).
const COMMON_TIMEZONES: &str = include_str!("../../data/common_timezones.txt");

/// The list of zones (`_get_timezones`, `lru_cache`): one name per line.
pub fn common_timezones() -> Vec<&'static str> {
    COMMON_TIMEZONES.lines().filter(|l| !l.is_empty()).collect()
}

/// `@frappe.whitelist() def get_timezones()`: `{"timezones": sorted(pytz.common_timezones)}`.
fn get_timezones<'a>(_ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let zones: Vec<Json> = common_timezones()
            .into_iter()
            .map(|z| Json::String(z.to_owned()))
            .collect();
        Ok(Some(json!({ "timezones": zones })))
    })
}

/// `get_all_roles()`: `Role.name NOT IN AUTOMATIC_ROLES AND disabled = 0 AND (restrict_to_domain IS NULL OR = ''
/// OR IN active_domains) ORDER BY name`, then Python `sorted()` (code point order). `frappe.get_active_domains()`
/// always contains `""`, so the `isin` branch is always active (U5 K5).
pub async fn all_roles(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let domains = karat_perm::boot::active_domains(ctx).await?;
    let mut sql = String::from(
        "SELECT `name` FROM `tabRole` WHERE `name` NOT IN ('Guest', 'All', 'Desk User', 'Administrator') \
         AND `disabled` = 0 AND (`restrict_to_domain` IS NULL OR `restrict_to_domain` = ''",
    );
    let mut params: Vec<Value> = Vec::new();
    if !domains.is_empty() {
        sql.push_str(" OR `restrict_to_domain` IN (");
        sql.push_str(&vec!["?"; domains.len()].join(", "));
        sql.push(')');
        params.extend(domains.iter().map(|d| Value::from(d.as_str())));
    }
    sql.push_str(") ORDER BY `name`");
    let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
    let mut roles: Vec<String> = rows
        .into_iter()
        .filter_map(|r| match r.get("name") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();
    roles.sort();
    Ok(roles)
}

fn get_all_roles<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let roles = all_roles(ctx).await?;
        Ok(Some(Json::Array(
            roles.into_iter().map(Json::String).collect(),
        )))
    })
}

/// `get_current_user_roles()`: `frappe.get_roles()` session user.
fn get_current_user_roles<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let roles = karat_perm::roles::session_roles(ctx).await?;
        Ok(Some(Json::Array(
            roles.iter().cloned().map(Json::String).collect(),
        )))
    })
}

/// `get_perm_info(role: str)`: `permissions.get_all_perms(role)` (U5 K5).
fn get_perm_info<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let role = args.str("role").unwrap_or_default().to_owned();
        let rows = karat_perm::perm_list::get_all_perms(ctx, &role).await?;
        Ok(Some(Json::Array(
            rows.iter().map(|r| Json::Object(row_json(r))).collect(),
        )))
    })
}

/// `has_email_account(email: str)`: `frappe.get_list("Email Account", filters={"email_id": email})`
/// (permission-checked).
fn has_email_account<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let email = args.get("email").cloned().unwrap_or(Json::Null);
        let mut kwargs = Map::new();
        kwargs.insert("filters".into(), json!({ "email_id": email }));
        let out = crate::client::frappe_get_list(ctx, "Email Account", kwargs).await?;
        Ok(Some(out.into_json()))
    })
}

/// `get_email_awaiting(user: str)`: another user -> `frappe.has_permission("User", "read", doc=user, throw=True)`,
/// then `frappe.get_all("User Email", fields=["email_account", "email_id"], filters={"awaiting_password": 1,
/// "parent": user, "used_oauth": 0})`.
fn get_email_awaiting<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let user = args.str("user").unwrap_or_default().to_owned();
        if user != ctx.user {
            karat_perm::has_permission_or_throw(ctx, HasPerm::new("User", "read").name(&user))
                .await?;
        }
        let a = ExecuteArgs::new()
            .set("fields", json!(["email_account", "email_id"]))
            .set(
                "filters",
                json!({ "awaiting_password": 1, "parent": user, "used_oauth": 0 }),
            );
        let rows = run_list(&mut CtxEnv::new(ctx), "User Email", a).await?;
        Ok(Some(Json::Array(
            rows.iter().map(|r| Json::Object(row_json(r))).collect(),
        )))
    })
}

/// `get_module_profile(module_profile: str)`: `frappe.has_permission("Module Profile", "read", throw=True)`, then
/// `frappe.get_doc("Module Profile", {"module_profile_name": module_profile}).get("block_modules")` (a list of
/// child documents, serialized with `Document.__json__` = `as_dict(no_nulls=True)`).
fn get_module_profile<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.get("module_profile").cloned().unwrap_or(Json::Null);
        karat_perm::has_permission_or_throw(ctx, HasPerm::new("Module Profile", "read")).await?;
        let loaded = rest::get_doc(
            ctx,
            "Module Profile",
            DocTarget::Filters(json!({ "module_profile_name": name })),
        )
        .await?;
        let mut out = Vec::new();
        for child in loaded
            .doc
            .children
            .get("block_modules")
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            out.push(Json::Object(karat_doc::as_dict(
                child,
                &loaded.metas,
                karat_doc::AsDict { no_nulls: true },
            )?));
        }
        Ok(Some(Json::Array(out)))
    })
}

/// `frappe.apps.get_apps()` (`@frappe.whitelist() @request_cache`).
fn get_apps<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let apps = karat_auth::apps::get_apps(ctx).await?;
        Ok(Some(Json::Array(apps)))
    })
}

/// `frappe.apps.get_incomplete_setup_route(current_app: str, app_route: str)` (`@frappe.whitelist()`).
fn get_incomplete_setup_route<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let arg = |name: &str| args.str(name).unwrap_or_default();
        let route =
            karat_auth::apps::get_incomplete_setup_route(ctx, arg("current_app"), arg("app_route"))
                .await?;
        Ok(Some(Json::String(route)))
    })
}

pub fn register(reg: &mut Registry) {
    let p = |name: &str| format!("{USER_PY}.{name}");
    // All are `@frappe.whitelist()` without an HTTP method restriction and without allow_guest.
    reg.method(MethodSpec::new(&p("get_timezones"), get_timezones));
    reg.method(MethodSpec::new(&p("get_all_roles"), get_all_roles));
    reg.method(MethodSpec::new(
        &p("get_current_user_roles"),
        get_current_user_roles,
    ));
    reg.method(
        MethodSpec::new(&p("get_perm_info"), get_perm_info)
            .params(&[Param::required("role", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new(&p("has_email_account"), has_email_account)
            .params(&[Param::required("email", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new(&p("get_email_awaiting"), get_email_awaiting)
            .params(&[Param::required("user", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new(&p("get_module_profile"), get_module_profile)
            .params(&[Param::required("module_profile", ParamType::Str)]),
    );
    reg.method(MethodSpec::new("frappe.apps.get_apps", get_apps));
    reg.method(
        MethodSpec::new(
            "frappe.apps.get_incomplete_setup_route",
            get_incomplete_setup_route,
        )
        .params(&[
            Param::required("current_app", ParamType::Str),
            Param::required("app_route", ParamType::Str),
        ]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    /// The generated data does not change silently: the count and the sha256 of the file equal the generator output for
    /// pytz 2025.2 in the image `karat-oracle:v16.63.1` (docs/m5/handoff-s15.md, section Notice).
    #[test]
    fn common_timezones_count_and_sha256() {
        let zones = common_timezones();
        assert_eq!(zones.len(), 433);
        let digest = Sha256::digest(COMMON_TIMEZONES.as_bytes());
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "f6b96f9e47cb7b5f113dfdbc5f687d42cb0f72eadb3239080a54ecef90fac2cb"
        );
        // Python `sorted()` on str = code point order = UTF-8 byte order.
        let mut sorted = zones.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, zones);
        assert_eq!(zones.first().copied(), Some("Africa/Abidjan"));
        assert!(zones.contains(&"Asia/Jakarta"));
    }
}
