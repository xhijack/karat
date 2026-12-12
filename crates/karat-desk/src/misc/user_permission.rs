//! `frappe/core/doctype/user_permission/user_permission.py:get_current_user_permissions` (FR-PERM-3,
//! docs/m2/perm.md 2.6): User Permission session user sebagai dict per DocType. Dipakai Desk
//! (`frappe.defaults.load_user_permission_from_boot` fallback, list view "Restrictions") dan menjadi jalur difftest
//! untuk struktur boot `user.user_permissions` (boot non-Administrator sendiri berjalan sejak S6b, M4-D6).

use karat_core::{BoxFuture, Ctx};
use karat_http::{Args, MethodResult, MethodSpec, Registry};

/// Path method.
pub const METHOD: &str =
    "frappe.core.doctype.user_permission.user_permission.get_current_user_permissions";

/// `@frappe.whitelist() def get_current_user_permissions()`: `get_user_permissions(frappe.session.user)`
/// (Administrator dan Guest `{}`; turunan nested set ber-bool).
fn get_current_user_permissions<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let user = ctx.user.clone();
        let up = karat_perm::get_user_permissions(ctx, &user).await?;
        Ok(Some(up.to_json()))
    })
}

pub fn register(reg: &mut Registry) {
    // `@frappe.whitelist()` tanpa batasan method HTTP; tanpa parameter.
    reg.method(MethodSpec::new(METHOD, get_current_user_permissions));
}
