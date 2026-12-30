//! `frappe/desk/form/load.py:getdoctype` (FR-META-4): meta bundle for Desk.

use karat_core::{BoxFuture, Ctx};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::Value as Json;

/// `@frappe.whitelist() def getdoctype(doctype: str, with_parent: int | bool = False)`.
///
/// No permission check besides the non-Guest whitelist (the same as upstream).
fn getdoctype<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let mut docs: Vec<Json> = Vec::new();
        let mut parent_dt = String::new();

        // "with parent (called from report builder)"
        if args.truthy("with_parent") {
            parent_dt = karat_meta::get_parent_dt(ctx, &doctype).await?;
            if !parent_dt.is_empty() {
                docs = karat_meta::get_meta_bundle(ctx, &parent_dt).await?;
                ctx.set_response("parent_dt", Json::String(parent_dt.clone()));
            }
        }
        if docs.is_empty() {
            docs = karat_meta::get_meta_bundle(ctx, &doctype).await?;
        }

        let target = if parent_dt.is_empty() {
            doctype.as_str()
        } else {
            parent_dt.as_str()
        };
        let user_settings =
            karat_meta::user_settings::get_user_settings(ctx, target, false).await?;
        ctx.set_response("user_settings", Json::String(user_settings));

        match ctx.response.get_mut("docs") {
            Some(Json::Array(existing)) => existing.extend(docs),
            _ => ctx.set_response("docs", Json::Array(docs)),
        }
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.desk.form.load.getdoctype", getdoctype).params(&[
            Param::required("doctype", ParamType::Str),
            Param::with_default("with_parent", ParamType::IntOrBool),
        ]),
    );
}
