//! `frappe/core/doctype/module_def/module_def.py:get_installed_apps` (187-188). Called by the Module Def form on
//! every `refresh` (`module_def.js`, options of `app_name`); the client calls `JSON.parse(r)`, so `message` must be
//! a **string**.

use karat_core::json::py_json_dumps;
use karat_core::{BoxFuture, Ctx};
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use serde_json::{Value as Json, json};

/// Path method.
pub const METHOD: &str = "frappe.core.doctype.module_def.module_def.get_installed_apps";

/// `get_installed_apps()`: `json.dumps(frappe.get_installed_apps())`. No permission check.
fn get_installed_apps<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let apps = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        Ok(Some(Json::String(py_json_dumps(&json!(*apps)))))
    })
}

pub fn register(reg: &mut Registry) {
    // `@frappe.whitelist()` without an HTTP method restriction; no parameters.
    reg.method(MethodSpec::new(METHOD, get_installed_apps));
}
