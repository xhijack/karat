//! Port of the User Invitation permission hooks of M5 S17 (S-PERM-01, FR-DESK-9, `docs/m5/plan.md` part 3.2 S17):
//! `frappe/core/doctype/user_invitation/user_invitation.py` `get_allowed_apps` (231-241),
//! `get_permission_query_conditions` (244-253), and `has_permission` (256-259), registered in
//! `frappe/hooks.py:has_permission`/`permission_query_conditions` for `User Invitation`.
//!
//! The apps that may invite are determined by the dict hook `user_invitation` per installed app
//! (`frappe.get_hooks( "user_invitation", app_name=app)`): an app is included when its `allowed_roles` keys intersect
//! with the user's roles. The frappe manifest only has `System Manager` (`hooks.py` 633-637); `karat_fixtures` does not
//! have this hook.
//!
//! Replicated upstream bug: `has_permission(doc, user=None, permission_type=None)` is called by
//! `permissions.py:has_controller_permissions` through `frappe.call(method, doc=doc, ptype=ptype, user=user,
//! debug=debug)`, and `frappe.get_newargs` drops kwargs that are not in the signature. `permission_type` is always
//! None, so the condition `permission_type != "delete"` is always true and `ptype` does not affect the result.

use super::{col, text};
use crate::roles;
use karat_core::{BoxFuture, Ctx, Document, FrappeError, FrappeResult};
use karat_db::query::plan::PermCond;
use karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook};
use sea_query::{Condition, Expr, ExprTrait};

const HAS_PERMISSION: &str = "frappe.core.doctype.user_invitation.user_invitation.has_permission";
const QUERY: &str =
    "frappe.core.doctype.user_invitation.user_invitation.get_permission_query_conditions";

/// Manifest paths of `has_permission` ported by this submodule.
pub const PORTED_HAS_PERMISSION: [&str; 1] = [HAS_PERMISSION];

/// Manifest paths of `permission_query_conditions` ported by this submodule.
pub const PORTED_QUERY: [&str; 1] = [QUERY];

/// This submodule's `has_permission` implementation for the manifest `path` (None = not owned by this submodule).
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook> {
    (path == HAS_PERMISSION).then_some(user_invitation_has_permission as HasPermissionHook)
}

/// This submodule's `permission_query_conditions` implementation for the manifest `path` (None = not owned by this
/// submodule).
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook> {
    (path == QUERY).then_some(user_invitation_query as QueryConditionHook)
}

/// `get_user(user)`: `user or frappe.session.user`.
fn user_or_session(ctx: &Ctx, user: &str) -> String {
    if user.is_empty() {
        ctx.user.clone()
    } else {
        user.to_owned()
    }
}

/// `get_allowed_apps(user)` on the list of installed apps (`frappe.get_installed_apps()` order) and the user's roles:
/// apps whose dict hook `user_invitation` has `allowed_roles` keys that intersect with `user_roles`. A hook that is not
/// a dict (an app without this hook gives `[]`) is skipped.
pub fn allowed_apps(installed: &[String], user_roles: &[String]) -> FrappeResult<Vec<String>> {
    let mut out = Vec::new();
    for app in installed {
        let hooks = karat_sdk::hooks::app_hooks(app).map_err(FrappeError::internal)?;
        let Some(hook) = hooks.dict("user_invitation") else {
            continue;
        };
        let only_for = hook
            .get("allowed_roles")
            .and_then(serde_json::Value::as_object);
        let Some(only_for) = only_for else {
            continue;
        };
        if only_for.keys().any(|r| user_roles.iter().any(|u| u == r)) {
            out.push(app.clone());
        }
    }
    Ok(out)
}

async fn user_allowed_apps(ctx: &mut Ctx, user: &str) -> FrappeResult<(bool, Vec<String>)> {
    let user_roles = roles::get_roles(ctx, user).await?;
    let system_manager = user_roles.iter().any(|r| r == "System Manager");
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    Ok((system_manager, allowed_apps(&installed, &user_roles)?))
}

/// `has_permission(doc, user, permission_type)`: `doc.app_name in get_allowed_apps(user)` (`permission_type` is always
/// None, see the module docs; an `app_name` of None is never in the list).
pub fn user_invitation_allows(doc: &Document, allowed: &[String]) -> bool {
    text(doc, "app_name").is_some_and(|app| allowed.contains(&app))
}

fn user_invitation_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        let (_, allowed) = user_allowed_apps(ctx, &user).await?;
        Ok(user_invitation_allows(doc, &allowed))
    })
}

/// `get_permission_query_conditions(user)`: System Manager without a condition; without permitted apps `"false"`;
/// otherwise `` `tabUser Invitation`.app_name IN ("<app>", ...) `` (a double-quoted string is a string literal in
/// MariaDB without `ANSI_QUOTES`, the same as a bind value).
pub fn user_invitation_condition(system_manager: bool, allowed: &[String]) -> Option<PermCond> {
    if system_manager {
        return None;
    }
    let cond = if allowed.is_empty() {
        Expr::cust("false")
    } else {
        col("User Invitation", "app_name").is_in(allowed.iter().map(String::as_str))
    };
    Some(PermCond::Expr(Condition::all().add(cond)))
}

fn user_invitation_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        let user_roles = roles::get_roles(ctx, &user).await?;
        if user_roles.iter().any(|r| r == "System Manager") {
            return Ok(None);
        }
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        let allowed = allowed_apps(&installed, &user_roles)?;
        Ok(user_invitation_condition(false, &allowed))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::Value;
    use sea_query::{Alias, MysqlQueryBuilder, Query};

    fn render(cond: &PermCond) -> String {
        let PermCond::Expr(c) = cond else {
            panic!("not an Expr");
        };
        Query::select()
            .column(Alias::new("name"))
            .from(Alias::new("t"))
            .cond_where(c.clone())
            .to_string(MysqlQueryBuilder)
    }

    fn apps() -> Vec<String> {
        vec!["frappe".to_owned(), "karat_fixtures".to_owned()]
    }

    #[test]
    fn app_allowed_by_allowed_roles() {
        let sm = vec!["All".to_owned(), "System Manager".to_owned()];
        assert_eq!(allowed_apps(&apps(), &sm).unwrap(), vec!["frappe"]);
        let regular = vec!["All".to_owned(), "KT User".to_owned()];
        assert!(allowed_apps(&apps(), &regular).unwrap().is_empty());
        assert!(allowed_apps(&[], &sm).unwrap().is_empty());
    }

    #[test]
    fn query_conditions() {
        assert!(user_invitation_condition(true, &[]).is_none());
        assert_eq!(
            render(&user_invitation_condition(false, &[]).unwrap()),
            "SELECT `name` FROM `t` WHERE false"
        );
        assert_eq!(
            render(&user_invitation_condition(false, &["frappe".to_owned()]).unwrap()),
            "SELECT `name` FROM `t` WHERE `tabUser Invitation`.`app_name` IN ('frappe')"
        );
    }

    #[test]
    fn has_permission_only_registered_app_name() {
        let mut doc = Document::new("User Invitation");
        let allowed = vec!["frappe".to_owned()];
        assert!(!user_invitation_allows(&doc, &allowed));
        doc.set("app_name", Value::from("frappe"));
        assert!(user_invitation_allows(&doc, &allowed));
        assert!(!user_invitation_allows(&doc, &[]));
        doc.set("app_name", Value::from("karat_fixtures"));
        assert!(!user_invitation_allows(&doc, &allowed));
    }

    #[test]
    fn path_registry() {
        assert!(has_permission_hook(HAS_PERMISSION).is_some());
        assert!(query_conditions_hook(QUERY).is_some());
        assert!(has_permission_hook(QUERY).is_none());
        assert!(query_conditions_hook(HAS_PERMISSION).is_none());
    }
}
