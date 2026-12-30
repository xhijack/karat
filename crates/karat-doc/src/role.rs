//! `Ported` Role controller (M5 S17, FR-DESK-9, M5-D12; ADR 0004 variant D+): `frappe/core/doctype/role/role.py`
//! (class `Role`, v16.63.1; docs/m5/users.md row `role.py`, W5).
//!
//! - `after_insert` (36-37): `frappe.cache.hdel("roles", "Administrator")`.
//! - `validate` (39-44): `disable_role` (46-50; a standard role is rejected, otherwise `remove_roles` 64-66 = `DELETE`
//!   of Has Role + a full `frappe.clear_cache()`), or `set_desk_properties` (59-61, Guest without `desk_access`); then
//!   `validate_homepage` (52-57).
//! - `on_update` (68-73): `has_value_changed("desk_access")` -> `update_user_type_on_change` (75-89).
//! - Document method `replicate_role` (91-116, whitelisted): [`METHODS`], run by `run_doc_method` v1/v2 with
//!   its arguments since G3-fix-u (K-M5-45 a; `ops::method_params`, the Role line of `CONTROLLER_ATTRS`).
//! - `before_rename` (32-34) is not claimed: D-4 through the dispatcher (rename M7, `SPEC.md:82`).
//!
//! Cache: `remove_roles` and `after_insert` change the source of the role cache (Has Role, the role list of
//! Administrator) in the request transaction, so the rest of the request reads roles in its own transaction
//! ([`karat_perm::cache::bypass`]) and dropping the user cache is repeated after commit and rollback (M5-D11 a,
//! K-M5-35): a reader in another process that fills Redis from the old committed data between the first drop and the
//! commit does not leave a stale value.

use crate::controller::{ControllerRegistry, DocController, DocMethod, Event};
use crate::{DocState, lifecycle, pyval};
use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Role";

/// `role.py:STANDARD_ROLES`.
pub const STANDARD_ROLES: [&str; 5] = [
    "Administrator",
    "System Manager",
    "Script Manager",
    "All",
    "Guest",
];

/// Events claimed (Role manifest: `after_insert`, `before_rename`, `on_update`, `validate`; not the rename).
pub const EVENTS: &[Event] = &[Event::AfterInsert, Event::Validate, Event::OnUpdate];

/// The ported `@frappe.whitelist()` methods of the class.
pub const METHODS: &[(&str, DocMethod)] = &[("replicate_role", replicate_role_method)];

/// Controller Role.
pub struct RoleController;

/// Register Role as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(RoleController));
}

impl DocController for RoleController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn methods(&self) -> &'static [(&'static str, DocMethod)] {
        METHODS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::AfterInsert => after_insert(ctx).await?,
                Event::Validate => validate(ctx, st).await?,
                Event::OnUpdate => on_update(ctx, st).await?,
                _ => {
                    return Err(FrappeError::internal(format!(
                        "RoleController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

fn doc_name(st: &DocState) -> String {
    st.doc.get("name").map(pyval::cstr).unwrap_or_default()
}

/// `after_insert`: `frappe.cache.hdel("roles", "Administrator")` (Administrator holds all roles). Repeated after commit
/// through `clear_user_cache("Administrator")` (a superset: Administrator's other user cache keys are dropped too).
async fn after_insert(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.site
        .cache
        .hdel("roles", &["Administrator"])
        .await
        .map_err(FrappeError::from)?;
    karat_perm::cache::bypass(ctx);
    karat_auth::session::clear_user_cache(ctx, "Administrator").await
}

/// `validate` (39-44).
async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.doc.get("disabled").is_some_and(pyval::truthy) {
        disable_role(ctx, st).await?;
    } else {
        set_desk_properties(st);
    }
    validate_homepage(ctx, st).await
}

/// `disable_role` (46-50): a standard role -> "Standard roles cannot be disabled"; otherwise `remove_roles`.
async fn disable_role(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let name = doc_name(st);
    if STANDARD_ROLES.contains(&name.as_str()) {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Standard roles cannot be disabled",
        ));
    }
    remove_roles(ctx, &name).await
}

/// `remove_roles` (64-66): `frappe.db.delete("Has Role", {"role": self.name})` (every `parenttype`: User, Role
/// Profile, Custom Role, Page, Report, ...), then a full `frappe.clear_cache()` (`clear_site_cache`, including
/// `local.role_permissions = {}`).
pub async fn remove_roles(ctx: &mut Ctx, role: &str) -> FrappeResult<()> {
    karat_db::sql(
        &mut ctx.db,
        "DELETE FROM `tabHas Role` WHERE `role` = ?",
        &[Value::from(role)],
    )
    .await?;
    karat_meta::cache::clear_site_cache(ctx)
        .await
        .map_err(FrappeError::from)?;
    karat_perm::cache::bypass(ctx);
    // Repeat after commit/rollback (the `roles` hash of all users, M5-D11 a); `clear_user_cache_all` also
    // drops it again now, which changes nothing after `clear_site_cache`.
    karat_auth::session::clear_user_cache_all(ctx).await
}

/// `set_desk_properties` (59-61): `self.name == "Guest"` -> `desk_access = 0`.
fn set_desk_properties(st: &mut DocState) {
    if doc_name(st) == "Guest" {
        st.doc.set("desk_access", Value::Int(0));
    }
}

/// `validate_homepage` (52-57): `frappe.request and self.home_page` -> `validate_path(home_page)`
/// (`website/path_resolver.py:validate_path`, `PathResolver(path).is_valid_path()`); `has_value_changed("home_page")`
/// -> `clear_routing_cache()` (`website/router.py`: the routing `redis_cache` function caches, which Karat does not
/// have, then `frappe.cache.delete_value("home_page")`).
async fn validate_homepage(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let home_page = st.doc.get("home_page").filter(|v| pyval::truthy(v));
    if let Some(path) = home_page
        && !ctx.request.is_none()
    {
        // STUB S-HTTP-24: `validate_path(home_page)` needs the website resolver of `karat-desk` (like `home_page` of
        // Website Settings, part c).
        return Err(FrappeError::not_implemented(format!(
            "Role.validate_homepage: validate_path({})",
            pyval::cstr(path)
        )));
    }
    if st.has_value_changed("home_page") {
        crate::cache_keys::delete(ctx, &[karat_auth::home::HOME_PAGE_HASH]).await?;
    }
    Ok(())
}

/// `on_update` (68-73; does nothing while an app is being installed).
async fn on_update(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if ctx.flags.in_install.is_some() {
        return Ok(());
    }
    if st.has_value_changed("desk_access") {
        update_user_type_on_change(ctx, st).await?;
    }
    Ok(())
}

/// Text column of an SQL row.
fn row_text(row: &karat_db::Row, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

/// `get_users(role)` (148-154): `frappe.get_all("Has Role", filters={"role": role, "parenttype": "User"},
/// fields=["parent"])`.
pub async fn get_users(ctx: &mut Ctx, role: &str) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `parent` FROM `tabHas Role` WHERE `role` = ? AND `parenttype` = 'User'",
        &[Value::from(role)],
    )
    .await?;
    Ok(rows.iter().filter_map(|r| row_text(r, "parent")).collect())
}

/// `update_user_type_on_change` (75-89): the users that hold this role minus the users whose `user_type` already
/// matches the role's desk access (`frappe.get_all("User", {"user_type": ...}, pluck="name")`), then per user
/// `set_system_user()` and `save()` (checks the session user's permission) when `user_type` changes. Upstream iterates
/// a Python `set` (the order depends on the per-process hash seed); Karat orders by name (deterministic).
async fn update_user_type_on_change(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let role = doc_name(st);
    let mut users = get_users(ctx, &role).await?;
    let desk = st.doc.get("desk_access").is_some_and(pyval::truthy);
    let role_user_type = if desk { "System User" } else { "Website User" };
    let same = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser` WHERE `user_type` = ?",
        &[Value::from(role_user_type)],
    )
    .await?;
    let same: std::collections::HashSet<String> =
        same.iter().filter_map(|r| row_text(r, "name")).collect();
    users.retain(|u| !same.contains(u));
    users.sort();
    users.dedup();
    for user in users {
        let Some(loaded) = crate::load::get_doc(ctx, crate::user::DOCTYPE, &user, false).await?
        else {
            return Err(crate::load::not_found(ctx, crate::user::DOCTYPE, &user));
        };
        let mut u = DocState::from_loaded(loaded.doc, loaded.metas);
        let before = u.doc.get("user_type").cloned().unwrap_or(Value::Null);
        crate::user::validate::set_system_user(ctx, &mut u).await?;
        let after = u.doc.get("user_type").cloned().unwrap_or(Value::Null);
        if !pyval::py_eq(&before, &after) {
            Box::pin(lifecycle::save(ctx, &mut u)).await?;
        }
    }
    Ok(())
}

/// Required text argument of `replicate_role(self, cur_role, new_role)`.
fn str_arg(args: &Map<String, Json>, key: &str) -> Option<String> {
    match args.get(key) {
        Some(Json::String(s)) => Some(s.clone()),
        Some(Json::Null) | None => None,
        Some(other) => Some(other.to_string()),
    }
}

/// The Python `TypeError` for a required positional argument that was not given.
fn missing_args(missing: &[&str]) -> FrappeError {
    let names: Vec<String> = missing.iter().map(|m| format!("'{m}'")).collect();
    let msg = match names.as_slice() {
        [one] => format!("Role.replicate_role() missing 1 required positional argument: {one}"),
        [a, b] => {
            format!("Role.replicate_role() missing 2 required positional arguments: {a} and {b}")
        }
        _ => "Role.replicate_role() missing required positional arguments".to_owned(),
    };
    FrappeError::new(ExcType::TypeError, msg)
}

/// Parameters of `replicate_role(self, cur_role: str, new_role: str)` (annotation order).
const REPLICATE_PARAMS: [&str; 2] = ["cur_role", "new_role"];

/// Document method `replicate_role(cur_role, new_role)` through `run_method` (G3-fix-u, K-M5-45 a): kwargs from
/// `run_doc_method` (v1 `**args` or one positional argument that the caller maps to `cur_role`, v2 `get_newargs`).
/// Upstream order: the whitelist `validate_argument_types` (`typing_validations.py: transform_parameter_types`, `str`
/// annotation, pydantic without number coercion) for the arguments that are present, then the CPython binding (unknown
/// keys, then missing required arguments).
fn replicate_role_method<'a>(
    ctx: &'a mut Ctx,
    _st: &'a mut DocState,
    args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        for k in REPLICATE_PARAMS {
            if let Some(v) = args.get(k)
                && !v.is_string()
            {
                return Err(FrappeError::new(
                    ExcType::FrappeTypeError,
                    format!(
                        "Argument '{k}' in 'frappe.core.doctype.role.role.Role.replicate_role' should be of type \
                         'str' but got '{}' instead.",
                        karat_db::query::py::type_name(v)
                    ),
                ));
            }
        }
        if let Some(key) = args
            .keys()
            .find(|k| !REPLICATE_PARAMS.contains(&k.as_str()))
        {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("Role.replicate_role() got an unexpected keyword argument '{key}'"),
            ));
        }
        let missing: Vec<&str> = REPLICATE_PARAMS
            .into_iter()
            .filter(|k| !args.contains_key(*k))
            .collect();
        if !missing.is_empty() {
            return Err(missing_args(&missing));
        }
        let cur_role = str_arg(&args, "cur_role").unwrap_or_default();
        let new_role = str_arg(&args, "new_role").unwrap_or_default();
        Ok(replicate_role(ctx, &cur_role, &new_role)
            .await?
            .map(Json::String))
    })
}

/// `replicate_role(cur_role, new_role)` (91-116): `only_for("System Manager")`; the new role already exists ->
/// `frappe.errprint("Role {new_role} already exist.")` (goes into `exc` of the response, result None); otherwise insert
/// the Role `{role_name: new_role}`, then for every rule of `get_permissions(role=cur_role)` (=
/// `permissions.py:get_all_perms`): `setup_custom_perms(perm.parent)` and insert a Custom DocPerm copy with
/// `role = new_role` (`name`, `creation`, `modified`, `modified_by`, `owner` are cleared; the insert checks the session
/// user's `create` permission). The `linked_doctypes` computed by `get_permissions` is dropped before the insert, so it
/// is not computed.
pub async fn replicate_role(
    ctx: &mut Ctx,
    cur_role: &str,
    new_role: &str,
) -> FrappeResult<Option<String>> {
    karat_perm::roles::only_for(ctx, &["System Manager"], true).await?;
    let exists = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabRole` WHERE `name` = ? LIMIT 1",
        &[Value::from(new_role)],
    )
    .await?;
    if exists
        .first()
        .and_then(|r| r.get("name"))
        .is_some_and(pyval::truthy)
    {
        ctx.error_log
            .push(format!("Role {new_role} already exist."));
        return Ok(None);
    }
    let mut values = IndexMap::new();
    values.insert("role_name".to_owned(), Value::from(new_role));
    let mut role = DocState::from_values(ctx, DOCTYPE, values).await?;
    Box::pin(lifecycle::insert(ctx, &mut role)).await?;
    let new_name = doc_name(&role);

    let perms = karat_perm::perm_list::get_all_perms(ctx, cur_role).await?;
    for perm in perms {
        if let Some(parent) = row_text(&perm, "parent") {
            crate::perm_admin::setup_custom_perms(ctx, &parent).await?;
        }
        let mut values: IndexMap<String, Value> = perm.into_iter().collect();
        for k in ["name", "creation", "modified", "modified_by", "owner"] {
            values.insert(k.to_owned(), Value::Null);
        }
        values.insert("role".to_owned(), Value::from(new_name.as_str()));
        let mut st = DocState::from_values(ctx, crate::custom_docperm::DOCTYPE, values).await?;
        Box::pin(lifecycle::insert(ctx, &mut st)).await?;
    }
    Ok(Some(new_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_claims_hooks_without_rename() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(RoleController.events(), EVENTS);
        assert!(!EVENTS.contains(&Event::BeforeRename));
        assert_eq!(RoleController.methods().len(), 1);
    }

    #[test]
    fn missing_argument_message_like_python() {
        assert_eq!(
            missing_args(&["new_role"]).message,
            "Role.replicate_role() missing 1 required positional argument: 'new_role'"
        );
        assert_eq!(
            missing_args(&["cur_role", "new_role"]).message,
            "Role.replicate_role() missing 2 required positional arguments: 'cur_role' and 'new_role'"
        );
    }
}
