//! Values for the System Settings form (`core/doctype/system_settings/system_settings.py:load`). The controller is
//! in `karat_doc::system_settings`.

use crate::boot::momentjs;
use crate::setup_wizard::stages;
use karat_core::{BoxFuture, Ctx, Value};
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use serde_json::{Map, Value as Json, json};

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(
        "frappe.core.doctype.system_settings.system_settings.load",
        load,
    ));
}

/// `load()`: the time zone options, and the values of all Select and Data fields. The form calls it on every
/// `refresh`.
fn load(ctx: &mut Ctx, _: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let roles = karat_perm::roles::session_roles(ctx).await?;
        if !roles.iter().any(|r| r == "System Manager") {
            return Err(ctx.permission_error());
        }
        let st = stages::system_settings(ctx).await?;
        let meta = karat_meta::get_meta(ctx, karat_doc::system_settings::DOCTYPE).await?;
        let mut defaults = Map::new();
        let shown = meta
            .fields
            .iter()
            .filter(|f| matches!(f.fieldtype(), "Select" | "Data"));
        for field in shown.filter_map(|f| f.fieldname()) {
            let value = st.doc.get(field).map_or(Json::Null, Value::to_json);
            defaults.insert(field.to_owned(), value);
        }
        Ok(Some(
            json!({ "timezones": momentjs::all_timezones()?, "defaults": defaults }),
        ))
    })
}
