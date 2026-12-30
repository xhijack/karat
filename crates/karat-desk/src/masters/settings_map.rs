//! The General tab of the DocType Settings dialog (`desk/doctype_settings/settings_map.py`).
//!
//! Frappe ships no DocType Settings Map at all, and saving one in Karat answers 501, so `get_settings_map` (called
//! only when `has_settings_map` is true) is not ported yet (S-HTTP-02).

use karat_core::{BoxFuture, Ctx};
use karat_doc::masters::dbapi;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::HasPerm;
use serde_json::json;

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(
            "frappe.desk.doctype_settings.settings_map.has_settings_map",
            has_settings_map,
        )
        .params(&[Param::required("doctype", ParamType::Str)]),
    );
}

/// `has_settings_map(doctype)`: also `false` when the user may not read the DocType.
fn has_settings_map(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        if !karat_perm::has_permission(ctx, HasPerm::new(&doctype, "read").quiet()).await? {
            return Ok(Some(json!(false)));
        }
        let filters = json!({ "applies_to_doctype": doctype, "is_active": 1 });
        let found = dbapi::exists(ctx, "DocType Settings Map", &filters).await?;
        Ok(Some(json!(found)))
    })
}
