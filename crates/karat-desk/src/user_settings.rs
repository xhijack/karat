//! The endpoints `frappe/model/utils/user_settings.py:get` and `save` (FR-DESK-3). The logic and storage are in
//! `karat_meta::user_settings`.

use karat_core::{BoxFuture, Ctx};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::user_settings;
use serde_json::Value as Json;

/// `@frappe.whitelist() def get(doctype: str)`: a JSON string (not an object).
fn get<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let s = user_settings::get_user_settings(ctx, &doctype, false).await?;
        Ok(Some(Json::String(s)))
    })
}

/// `@frappe.whitelist() def save(doctype: str, user_settings: str)`: Desk calls it with the QUERY method
/// (without CSRF, the transaction is rolled back; it is only stored in the cache).
fn save<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let raw = args.str("user_settings").unwrap_or_default().to_owned();
        let parsed = user_settings::save(ctx, &doctype, &raw).await?;
        Ok(Some(parsed))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.model.utils.user_settings.get", get)
            .params(&[Param::required("doctype", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new("frappe.model.utils.user_settings.save", save).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("user_settings", ParamType::Str),
        ]),
    );
}
