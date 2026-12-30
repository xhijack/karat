//! Desk tour status per user, `User.onboarding_status` (M6 S34, K-M6-115; v16.63.1):
//! `desk/doctype/form_tour/form_tour.py` (`reset_tour`, `update_user_status`) and `frappe/onboarding.py`
//! (`get_onboarding_status`, `update_user_onboarding_status`).

use super::dashboards::set_value;
use super::onboarding::refuse_pulse;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_db::query::py;
use karat_doc::cache_keys;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::Value as Json;

const FIELD: &str = "onboarding_status";

fn no_attribute(value: &Json, attr: &str) -> FrappeError {
    let kind = py::type_name(value);
    FrappeError::new(
        ExcType::AttributeError,
        format!("'{kind}' object has no attribute '{attr}'"),
    )
}

/// The raw `onboarding_status` of the session user.
async fn status_of_session(ctx: &mut Ctx) -> FrappeResult<Json> {
    let user = Value::from(ctx.user.as_str());
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `onboarding_status` FROM `tabUser` WHERE `name` = ?",
        &[user],
    )
    .await?;
    let status = rows.first().and_then(|r| r.get(FIELD));
    Ok(status.map_or(Json::Null, Value::to_json))
}

async fn save_status(ctx: &mut Ctx, user: &str, status: String) -> FrappeResult<()> {
    set_value(ctx, ("User", user), FIELD, Value::Str(status), false).await
}

/// `reset_tour(tour_name)`: System Manager only; the tour is removed from the status of every user.
fn reset_tour(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let tour = args.str("tour_name").unwrap_or_default();
        let users = karat_db::sql(
            &mut ctx.db,
            "SELECT `name`, `onboarding_status` FROM `tabUser`",
            &[],
        )
        .await?;
        for row in users {
            let raw = row.get(FIELD).map_or(Json::Null, Value::to_json);
            let mut status = karat_core::json::parse_json(&raw)?;
            let Json::Object(tours) = &mut status else {
                return Err(no_attribute(&status, "pop"));
            };
            tours.shift_remove(tour);
            let user = row.get("name").and_then(Value::as_str).unwrap_or_default();
            save_status(ctx, user, karat_core::json::as_json(&status)).await?;
        }
        // Upstream drops the `bootinfo` of each user one by one.
        cache_keys::delete(ctx, &["bootinfo"]).await?;
        ctx.msgprint(MsgPrint::new("Successfully reset onboarding status for all users.").alert())?;
        Ok(None)
    })
}

/// `update_user_status(value, step)`: the text `value` is stored as it is.
fn update_user_status(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let arg = |key: &str| args.get(key).cloned().unwrap_or_default();
        for (key, attr) in [("step", "parent"), ("value", "is_completed")] {
            let parsed = karat_core::json::parse_json(&arg(key))?;
            if !parsed.is_object() {
                return Err(no_attribute(&parsed, attr));
            }
        }
        refuse_pulse(ctx, "update_user_status")?;
        let user = ctx.user.clone();
        let value = args.str("value").unwrap_or_default().to_owned();
        save_status(ctx, &user, value).await?;
        cache_keys::hdel(ctx, "bootinfo", &user).await?;
        Ok(None)
    })
}

/// `get_onboarding_status()`.
fn get_onboarding_status(ctx: &mut Ctx, _args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let raw = status_of_session(ctx).await?;
        if !py::truthy(&raw) {
            return Ok(Some(serde_json::json!({})));
        }
        karat_core::json::parse_json(&raw).map(Some)
    })
}

/// `update_user_onboarding_status(steps, appName)`.
fn update_user_onboarding_status(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let steps = args.str("steps").unwrap_or_default();
        let steps = karat_meta::user_settings::json_loads_stdlib(steps)?;
        let raw = status_of_session(ctx).await?;
        let mut status = karat_core::json::parse_json(&raw)?;
        let Json::Object(apps) = &mut status else {
            let kind = py::type_name(&status);
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("'{kind}' object does not support item assignment"),
            ));
        };
        let app = args.str("appName").unwrap_or_default();
        apps.insert(format!("{app}_onboarding_status"), steps);
        let user = ctx.user.clone();
        save_status(ctx, &user, karat_core::json::py_json_dumps(&status)).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    const TOUR: &str = "frappe.desk.doctype.form_tour.form_tour";
    let text = |name: &'static str| Param::required(name, ParamType::Str);
    reg.method(
        MethodSpec::new(&format!("{TOUR}.reset_tour"), reset_tour).params(&[text("tour_name")]),
    );
    reg.method(
        MethodSpec::new(&format!("{TOUR}.update_user_status"), update_user_status)
            .params(&[text("value"), text("step")]),
    );
    reg.method(MethodSpec::new(
        "frappe.onboarding.get_onboarding_status",
        get_onboarding_status,
    ));
    reg.method(
        MethodSpec::new(
            "frappe.onboarding.update_user_onboarding_status",
            update_user_onboarding_status,
        )
        .params(&[text("steps"), text("appName")]),
    );
}
