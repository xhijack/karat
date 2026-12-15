//! Method dan job modul `frappe/core/doctype/user/user.py` milik M5 S17 (FR-DESK-9, M5-D12, A3):
//!
//! | Method / job | Upstream |
//! | --- | --- |
//! | `bulk_add_roles`, `bulk_remove_roles` (`@whitelist(methods=["POST"])`) | `user.py` 1791-1852 (`user_list.js:74`) |
//! | job `_assign_roles`, `_unassign_roles` (antrean `long`, > 20 user) | `user.py` 1871-1882 |
//! | job `create_contact` (di-enqueue `User.on_update` sesudah commit) | `user.py` 1626-1689 |
//!
//! Logika ada di [`karat_doc::user::roles`] dan [`karat_doc::contact::create_contact`]; modul ini hanya mengikat
//! argumen HTTP dan job. Nama berkas mengikuti baris kepemilikan S17 (`impersonate` menyusul di berkas ini).

use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use karat_doc::user::roles::{self, BulkOp};
use karat_http::registry::{Atom, JobSpec};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};

/// Prefix path method modul `user.py`.
const USER_PY: &str = "frappe.core.doctype.user.user";

/// Anotasi `users: str | list`, `roles: str | list`.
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

/// `create_contact(user, ignore_links=False, ignore_mandatory=False)`; `user` = field User yang dikirim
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
    fn spesifikasi_method_dan_job() {
        let mut reg = Registry::new();
        register(&mut reg);
        for m in ["bulk_add_roles", "bulk_remove_roles"] {
            let spec = reg.get(&format!("{USER_PY}.{m}")).unwrap();
            assert!(spec.methods.allows("POST"), "{m}");
            assert!(!spec.methods.allows("GET"), "{m}");
            assert!(!spec.allow_guest, "{m}");
            assert!(spec.param("users").is_some() && spec.param("roles").is_some());
        }
        for j in [
            roles::ASSIGN_ROLES,
            roles::UNASSIGN_ROLES,
            karat_doc::user::update::CREATE_CONTACT,
        ] {
            assert!(reg.get_job(j).is_some(), "{j}");
        }
    }
}
