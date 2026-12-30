//! Methods and jobs of the module `frappe/core/doctype/user/user.py` that belong to M5 S17 (FR-DESK-9, M5-D12, A3):
//!
//! | Method / job | Upstream |
//! | --- | --- |
//! | `bulk_add_roles`, `bulk_remove_roles` (`@whitelist(methods=["POST"])`) | `user.py` 1791-1852 (`user_list.js:74`) |
//! | job `_assign_roles`, `_unassign_roles` (queue `long`, > 20 users) | `user.py` 1871-1882 |
//! | job `create_contact` (enqueued by `User.on_update` after commit) | `user.py` 1626-1689 |
//! | `impersonate(user, reason)` (`@whitelist(methods=["POST"])`) | `user.py` 1734-1770, `auth.py:LoginManager.impersonate` |
//!
//! The logic is in [`karat_doc::user::roles`], [`karat_doc::contact::create_contact`], and
//! [`karat_auth::login::impersonate`]; this module binds the HTTP arguments and the jobs.

use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::user::roles::{self, BulkOp};
use karat_doc::validators::escape_html;
use karat_http::registry::{Atom, JobSpec};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};

/// The path prefix of the `user.py` module's methods.
const USER_PY: &str = "frappe.core.doctype.user.user";

/// The annotations `users: str | list`, `roles: str | list`.
const STR_OR_LIST: ParamType = ParamType::Union(&[Atom::Str, Atom::List]);

fn bulk_add_roles<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move { bulk(ctx, &args, BulkOp::Add).await })
}

fn bulk_remove_roles<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move { bulk(ctx, &args, BulkOp::Remove).await })
}

async fn bulk(ctx: &mut Ctx, args: &Args, op: BulkOp) -> MethodResult {
    let users = args.get("users").cloned().unwrap_or(Json::Null);
    let roles_arg = args.get("roles").cloned().unwrap_or(Json::Null);
    roles::bulk_roles(ctx, &users, &roles_arg, op).await?;
    Ok(None)
}

fn assign_roles_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let (users, roles_list) = roles::job_args(&kwargs)?;
        roles::run_bulk(ctx, &users, &roles_list, BulkOp::Add).await?;
        Ok(None)
    })
}

fn unassign_roles_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let (users, roles_list) = roles::job_args(&kwargs)?;
        roles::run_bulk(ctx, &users, &roles_list, BulkOp::Remove).await?;
        Ok(None)
    })
}

/// `create_contact(user, ignore_links=False, ignore_mandatory=False)`; `user` = the User fields sent by
/// `on_update` (`karat_doc::user::update::CONTACT_FIELDS`).
fn create_contact_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let Some(Json::Object(user)) = kwargs.get("user") else {
            return Err(FrappeError::new(
                ExcType::TypeError,
                "create_contact() missing 1 required positional argument: 'user'",
            ));
        };
        let flag = |k: &str| {
            kwargs
                .get(k)
                .is_some_and(|v| karat_doc::pyval::truthy(&karat_doc::pyval::from_json(v)))
        };
        karat_doc::contact::create_contact(
            ctx,
            user,
            flag("ignore_links"),
            flag("ignore_mandatory"),
        )
        .await?;
        Ok(None)
    })
}

/// `impersonate(user, reason)`: `frappe.has_permission("User", "impersonate", doc=user, throw=True)`; Activity Log
/// `Impersonate` (`insert(ignore_permissions=True, ignore_links=True)`); Notification Log `Alert` for that User
/// (`insert(ignore_permissions=True)`); a "Security Alert" email if there is an outgoing Email Account; then
/// `frappe.local.login_manager.impersonate(user)` (a new session of that User with `impersonated_by`, cookies, body
/// `message`/`home_page`/`full_name`; the method result is None).
fn impersonate<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let user = args.str("user").unwrap_or_default().to_owned();
        let reason = args.str("reason").unwrap_or_default().to_owned();
        let mut req = karat_perm::HasPerm::new("User", "impersonate");
        req.target = karat_perm::Target::Name(&user);
        karat_perm::has_permission_or_throw(ctx, req).await?;
        let impersonator = ctx.user.clone();
        let subject = format!("User {impersonator} impersonated as {user}");
        karat_doc::activity_log::add_authentication_log(
            ctx,
            karat_http::AuthLog {
                subject: &subject,
                user: &user,
                operation: "Impersonate",
                status: "Success",
            },
        )
        .await?;
        let mut n = karat_doc::DocState::new_doc(ctx, "Notification Log").await?;
        n.doc.set("for_user", Value::from(user.as_str()));
        n.doc.set("from_user", Value::from(impersonator.as_str()));
        n.doc.set(
            "subject",
            Value::from(format!(
                "{impersonator} just impersonated as you. They gave this reason: {reason}"
            )),
        );
        n.doc.set("type", Value::from("Alert"));
        n.flags.ignore_permissions = true;
        karat_doc::lifecycle::insert(ctx, &mut n).await?;
        let message = format!(
            "User {} has started an impersonation session as you. <br><br><b>Reason provided:</b> {}",
            escape_html(&impersonator),
            escape_html(&reason)
        );
        let subject = "Security Alert: Your account is being impersonated";
        karat_doc::user::mail::send_security_alert(ctx, &user, subject, message).await?;
        karat_auth::login::impersonate(ctx, &user).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    let p = |name: &str| format!("{USER_PY}.{name}");
    reg.method(
        MethodSpec::new(&p("bulk_add_roles"), bulk_add_roles)
            .methods(&["POST"])
            .params(&[
                Param::required("users", STR_OR_LIST),
                Param::required("roles", STR_OR_LIST),
            ]),
    );
    reg.method(
        MethodSpec::new(&p("bulk_remove_roles"), bulk_remove_roles)
            .methods(&["POST"])
            .params(&[
                Param::required("users", STR_OR_LIST),
                Param::required("roles", STR_OR_LIST),
            ]),
    );
    reg.method(
        MethodSpec::new(&p("impersonate"), impersonate)
            .methods(&["POST"])
            .params(&[
                Param::required("user", ParamType::Str),
                Param::required("reason", ParamType::Str),
            ]),
    );
    reg.job(JobSpec::new(roles::ASSIGN_ROLES, assign_roles_job));
    reg.job(JobSpec::new(roles::UNASSIGN_ROLES, unassign_roles_job));
    reg.job(JobSpec::new(
        karat_doc::user::update::CREATE_CONTACT,
        create_contact_job,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_and_job_specs() {
        let mut reg = Registry::new();
        register(&mut reg);
        for m in ["bulk_add_roles", "bulk_remove_roles", "impersonate"] {
            let spec = reg.get(&format!("{USER_PY}.{m}")).unwrap();
            assert!(spec.methods.allows("POST"), "{m}");
            assert!(!spec.methods.allows("GET"), "{m}");
            assert!(!spec.allow_guest, "{m}");
        }
        let imp = reg.get(&format!("{USER_PY}.impersonate")).unwrap();
        assert!(imp.param("user").is_some() && imp.param("reason").is_some());
        for j in [
            roles::ASSIGN_ROLES,
            roles::UNASSIGN_ROLES,
            karat_doc::user::update::CREATE_CONTACT,
        ] {
            assert!(reg.get_job(j).is_some(), "{j}");
        }
    }
}
