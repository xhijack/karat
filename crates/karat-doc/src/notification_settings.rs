//! `frappe/desk/doctype/notification_settings/notification_settings.py` (FR-DESK-2, M4 S6b N6):
//!
//! - the `NotificationSettings` controller: the only hook of its class is `on_update` (manifest
//!   `core_controllers.v16.63.1.json`) = `desk/notifications.py:clear_notification_config(frappe.session.user)`
//!   (`frappe.cache.hdel("notification_config", user)`), so this DocType has status `Ported` (ADR 0004 item 7).
//!   The module hooks `has_permission`/`get_permission_query_conditions` stay on the `karat-perm` path;
//! - `create_notification_settings(user)` with `get_default_email_notification_types`, called by
//!   `boot.py:get_notification_settings` for a user that has no document yet (docs/m1/boot.md J11).

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::{DocState, child, lifecycle};
use karat_core::{BoxFuture, Ctx, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use karat_meta::query_env::CtxEnv;
use serde_json::{Value as Json, json};
use std::sync::Arc;

/// DocType name.
pub const DOCTYPE: &str = "Notification Settings";

/// Table MultiSelect field of email notification types.
const EMAIL_TYPES_FIELD: &str = "email_notification_types";

const EVENTS: &[Event] = &[Event::OnUpdate];

/// The `NotificationSettings` class.
#[derive(Debug, Default)]
pub struct NotificationSettingsController;

impl DocController for NotificationSettingsController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        _st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            if ev == Event::OnUpdate {
                // `clear_notification_config(frappe.session.user)`.
                let user = ctx.user.clone();
                crate::cache_keys::hdel(ctx, "notification_config", &user).await?;
            }
            Ok(None)
        })
    }
}

/// Register the controller in the built-in registry ([`ControllerRegistry::builtin`]).
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(NotificationSettingsController));
}

/// `get_default_email_notification_types()`: Notification Types that are `enabled` (default order of `frappe.get_all`,
/// `pluck`) except those in the `notification_skip_email_types` hook (`notification_log.py:get_skip_email_types`).
pub async fn default_email_notification_types(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    let skip: Vec<String> = hooks
        .strs("notification_skip_email_types")
        .into_iter()
        .map(str::to_owned)
        .collect();
    let args = ExecuteArgs::new()
        .set("filters", json!({"enabled": 1}))
        .set("fields", json!(["name"]));
    let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), "Notification Type", args).await?;
    Ok(rows
        .iter()
        .filter_map(|r| match r.get("name") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .filter(|n| !skip.contains(n))
        .collect())
}

/// `create_notification_settings(user)`:
///
/// ```python
/// if not frappe.db.exists("Notification Settings", user):
///     _doc = frappe.new_doc("Notification Settings")
///     _doc.name = user
///     for notification_type in get_default_email_notification_types():
///         _doc.append("email_notification_types", {"notification_type": notification_type})
///     _doc.insert(ignore_permissions=True)
/// ```
pub async fn create_notification_settings(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    let exists = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabNotification Settings` WHERE `name` = ? LIMIT 1",
        &[Value::from(user)],
    )
    .await?;
    if !exists.is_empty() {
        return Ok(());
    }
    let mut st = DocState::new_doc(ctx, DOCTYPE).await?;
    st.doc.set("name", Value::from(user));
    for notification_type in default_email_notification_types(ctx).await? {
        child::append(
            &mut st.doc,
            &st.metas,
            EMAIL_TYPES_FIELD,
            Value::Json(json!({"notification_type": notification_type})),
        )?;
    }
    st.flags.ignore_permissions = true;
    lifecycle::insert(ctx, &mut st).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_as_ported_on_update() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(reg.ported_events(), vec![(DOCTYPE, EVENTS)]);
        assert!(reg.internal_doctypes().is_empty());
    }
}
