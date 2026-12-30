//! Notification Type (`desk/doctype/notification_type/notification_type.py`).

use super::dbapi::{self, field, pluck};
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::{DocState, child, guard, lifecycle, notification_settings};
use karat_core::jobs::EnqueueRequest;
use karat_core::{BoxFuture, Ctx, FrappeResult, MsgPrint, Value};
use karat_db::query::ExecuteArgs;
use karat_http::registry::JobSpec;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Notification Type";
/// `BUILTIN_TYPE_NAMES`.
const BUILTIN: [&str; 5] = ["Mention", "Energy Point", "Assignment", "Share", "Alert"];

const GET_TYPES: &str =
    "frappe.desk.doctype.notification_type.notification_type.get_notification_types";
const ENABLE_EMAIL: &str =
    "frappe.desk.doctype.notification_type.notification_type.enable_email_for_all_users";
/// Belongs to `notification_settings.py`; it only reads Notification Type.
const GET_EMAILABLE: &str = "frappe.desk.doctype.notification_settings.notification_settings.get_emailable_notification_types";
const SEED: &str =
    "frappe.desk.doctype.notification_type.notification_type.seed_type_into_settings";

struct NotificationType;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(NotificationType));
}

pub fn register_http(reg: &mut Registry) {
    reg.method(MethodSpec::new(GET_TYPES, get_notification_types));
    reg.method(MethodSpec::new(GET_EMAILABLE, get_emailable_types));
    reg.method(
        MethodSpec::new(ENABLE_EMAIL, enable_email_for_all_users)
            .params(&[Param::required("notification_type", ParamType::Str)]),
    );
    reg.job(JobSpec::new(SEED, seed_type_into_settings));
}

impl DocController for NotificationType {
    fn events(&self) -> &'static [Event] {
        &[Event::OnTrash]
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            if ev != Event::OnTrash {
                return Err(dbapi::unclaimed(DOCTYPE, ev));
            }
            let name = field(st, "name");
            let migrating = ctx.flags.in_migrate || ctx.flags.in_patch;
            if BUILTIN.contains(&name.as_str()) && !migrating {
                let message = format!(
                    "<strong>{name}</strong> is a built-in Notification Type and cannot be deleted. Disable it \
                     instead."
                );
                return Err(dbapi::throw(ctx, message));
            }
            Ok(None)
        })
    }
}

fn get_notification_types<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["Desk User", "System Manager"], false).await?;
        let args = ExecuteArgs::new()
            .set("filters", json!({ "enabled": 1 }))
            .set("fields", json!(["name", "type_name", "enabled"]));
        let rows = dbapi::get_all(ctx, DOCTYPE, args).await?;
        let rows: Vec<Json> = rows
            .iter()
            .map(|r| r.iter().map(|(k, v)| (k.clone(), v.to_json())).collect())
            .map(Json::Object)
            .collect();
        // `@http_cache(max_age=300, stale_while_revalidate=60 * 60)`: only successful responses.
        if ctx.request.method == "GET"
            && ctx.request.path.contains(GET_TYPES)
            && let Ok(value) = "private,max-age=300,stale-while-revalidate=3600".parse()
        {
            ctx.response_headers.insert("cache-control", value);
        }
        Ok(Some(Json::Array(rows)))
    })
}

/// `get_emailable_notification_types()`: the email type options in the Notification Settings form.
fn get_emailable_types<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["Desk User", "System Manager"], false).await?;
        let names = pluck(ctx, DOCTYPE, json!({ "enabled": 1 }), "name").await?;
        Ok(Some(json!(names)))
    })
}

fn enable_email_for_all_users<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.str("notification_type").unwrap_or_default().to_owned();
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let filters = json!(name);
        if !dbapi::exists(ctx, DOCTYPE, &filters).await? {
            let message = format!("<strong>{name}</strong> does not exist");
            return Err(dbapi::throw(ctx, message));
        }
        let enabled = dbapi::get_value(ctx, DOCTYPE, &filters, "enabled").await?;
        if !enabled.as_ref().is_some_and(crate::pyval::truthy) {
            let message = "Enable the notification type before emailing it to users.";
            return Err(dbapi::throw(ctx, message));
        }
        let hooks = guard::hooks(ctx).await?;
        if hooks
            .strs("notification_skip_email_types")
            .contains(&name.as_str())
        {
            let message = format!("{name} never sends email, so it cannot be enabled for users.");
            return Err(dbapi::throw(ctx, message));
        }
        let mut req = EnqueueRequest::new(SEED);
        req.enqueue_after_commit = true;
        req.kwargs.insert("notification_type".to_owned(), filters);
        ctx.enqueue(req).await?;
        let message = format!(
            "Enabling email for <strong>{name}</strong> across all users in the background."
        );
        ctx.msgprint(MsgPrint::new(message).alert())?;
        Ok(None)
    })
}

/// Job: add this type to every Notification Settings that does not have it yet.
fn seed_type_into_settings<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        const SETTINGS: &str = notification_settings::DOCTYPE;
        let name = kwargs.get("notification_type").cloned().unwrap_or_default();
        if !dbapi::exists(ctx, DOCTYPE, &name).await? {
            return Ok(None);
        }
        for user in pluck(ctx, SETTINGS, json!({}), "name").await? {
            let filters = json!({ "parent": user, "notification_type": name });
            if dbapi::exists(ctx, "Notification Type Preference", &filters).await? {
                continue;
            }
            let mut settings = dbapi::get_doc(ctx, SETTINGS, &user).await?;
            let row = Value::Json(json!({ "notification_type": name }));
            child::append(
                &mut settings.doc,
                &settings.metas,
                "email_notification_types",
                row,
            )?;
            settings.flags.ignore_permissions = true;
            lifecycle::save(ctx, &mut settings).await?;
        }
        Ok(None)
    })
}
