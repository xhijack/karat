//! `Ported` Notification Log controller and the `make_notification_logs` job (M5 S14, M5-D13, M5-D17;
//! `frappe/desk/doctype/notification_log/notification_log.py`).
//!
//! - `before_insert` (40-58): mirrors `title`/`subject` and `description`/`email_content`; `app` comes from
//!   `_resolve_app_for_doctype(document_type)` (80-92).
//! - `after_insert` (60-69): realtime `notification` to the user `for_user` after commit, `set_notifications_as_unseen`
//!   (Notification Settings `seen` 0, `update_modified=False`), then an email when
//!   `is_email_notifications_enabled_for_type` and there is an outgoing Email Account.
//! - [`make_notification_logs`] (166-178): a `default` queue job from
//!   [`crate::collab::notification::enqueue_create_notification`]; `_get_user_ids` matches the user's **email**
//!   (`email IN users`, not `name`; T-12), `is_notifications_enabled`, `for_user != from_user` except for the types in
//!   `notification_self_notify_types` (`Alert`).

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::pyval;
use karat_core::email::SendMail;
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;

/// DocType name.
pub const DOCTYPE: &str = "Notification Log";

/// `frappe.get_hooks("notification_self_notify_types")` of the frappe app (`hooks.py`; karat_fixtures has no hook).
pub const SELF_NOTIFY_TYPES: [&str; 1] = ["Alert"];

/// `frappe.get_hooks("notification_skip_email_types")` app frappe.
pub const SKIP_EMAIL_TYPES: [&str; 1] = ["Alert"];

/// Events claimed by [`NotificationLogController`] (manifest: `after_insert`, `before_insert`).
pub const EVENTS: &[Event] = &[Event::BeforeInsert, Event::AfterInsert];

/// Controller Notification Log.
#[derive(Debug, Default, Clone, Copy)]
pub struct NotificationLogController;

/// Registration with status `Ported` (called by [`crate::collab::register`]).
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(NotificationLogController));
}

fn truthy(st: &DocState, field: &str) -> bool {
    st.doc.get(field).is_some_and(pyval::truthy)
}

fn get(st: &DocState, field: &str) -> Value {
    st.doc.get(field).cloned().unwrap_or(Value::Null)
}

/// `NotificationLog.before_insert()`.
async fn before_insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !truthy(st, "title") && truthy(st, "subject") {
        st.doc.set("title", get(st, "subject"));
    }
    if !truthy(st, "subject") && truthy(st, "title") {
        st.doc.set("subject", get(st, "title"));
    }
    if !truthy(st, "description") && truthy(st, "email_content") {
        st.doc.set("description", get(st, "email_content"));
    }
    if !truthy(st, "email_content") && truthy(st, "description") {
        st.doc.set("email_content", get(st, "description"));
    }
    if !truthy(st, "app") && truthy(st, "document_type") {
        let dt = pyval::cstr(&get(st, "document_type"));
        let app = resolve_app_for_doctype(ctx, &dt).await?;
        st.doc.set("app", app.map_or(Value::Null, Value::from));
    }
    Ok(())
}

/// `_resolve_app_for_doctype(doctype)` (80-92): `get_module_app(get_doctype_module(doctype))`; a DocType or module
/// that does not exist -> `None` (`frappe.clear_last_message()`). `get_doctype_module` reads `tabDocType.module`;
/// `get_module_app` uses `frappe.local.module_app` (modules.txt of the installed apps, `ServerPaths`), with
/// `tabModule Def.app_name` as fallback for a `Ctx` without `ServerPaths` (DB tests outside the pipeline).
pub async fn resolve_app_for_doctype(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Option<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `module` FROM `tabDocType` WHERE `name` = ?",
        &[Value::from(doctype)],
    )
    .await?;
    let Some(module) = rows
        .first()
        .and_then(|r| r.get("module"))
        .filter(|m| !m.is_null())
        .map(pyval::cstr)
    else {
        return Ok(None);
    };
    if let Some(paths) = karat_http::ServerPaths::of(ctx) {
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        return Ok(karat_meta::modules::module_app(&paths.apps, &installed, &module).ok());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `app_name` FROM `tabModule Def` WHERE `name` = ?",
        &[Value::from(module.as_str())],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("app_name"))
        .filter(|a| !a.is_null())
        .map(pyval::cstr))
}

/// `set_notifications_as_unseen(user)` (309-313): `frappe.db.set_value("Notification Settings", user, "seen", 0,
/// update_modified=False)`; a document that does not exist writes nothing.
pub async fn set_notifications_as_unseen(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabNotification Settings` SET `seen` = 0 WHERE `name` = ?",
        &[Value::from(user)],
    )
    .await?;
    Ok(())
}

/// Value of a field of the user's Notification Settings (`frappe.db.get_value("Notification Settings", user, field)`):
/// `None` when the document does not exist.
async fn settings_value(ctx: &mut Ctx, user: &str, field: &str) -> FrappeResult<Option<Value>> {
    let sql = format!(
        "SELECT {} FROM `tabNotification Settings` WHERE `name` = ?",
        karat_db::quote_ident(field)
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(user)]).await?;
    Ok(rows
        .first()
        .map(|r| r.get(field).cloned().unwrap_or(Value::Null)))
}

/// `notification_settings.py:is_notifications_enabled(user)` (41-45): `enabled` None (no document) -> True.
pub async fn is_notifications_enabled(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    Ok(match settings_value(ctx, user, "enabled").await? {
        None | Some(Value::Null) => true,
        Some(v) => pyval::truthy(&v),
    })
}

/// `notification_settings.py:is_email_notifications_enabled_for_type(user, notification_type)` (70-100).
async fn is_email_notifications_enabled_for_type(
    ctx: &mut Ctx,
    user: &str,
    notification_type: &str,
) -> FrappeResult<bool> {
    match settings_value(ctx, user, "enable_email_notifications").await? {
        Some(v) if !v.is_null() && !pyval::truthy(&v) => return Ok(false),
        _ => {}
    }
    if SKIP_EMAIL_TYPES.contains(&notification_type) {
        return Ok(false);
    }
    if settings_value(ctx, user, "name").await?.is_none() {
        return Ok(true);
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT 1 AS x FROM `tabNotification Type Preference` WHERE `parent` = ? \
         AND `parenttype` = 'Notification Settings' AND `parentfield` = 'email_notification_types' \
         AND `notification_type` = ? LIMIT 1",
        &[Value::from(user), Value::from(notification_type)],
    )
    .await?;
    Ok(!rows.is_empty())
}

/// `send_notification_email(doc)`.
async fn send_email(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let text = |st: &DocState, field: &str| pyval::cstr(&get(st, field));
    let sql = "SELECT `email` FROM `tabUser` WHERE `name` = ?";
    let user = [Value::from(text(st, "for_user"))];
    let rows = karat_db::sql(&mut ctx.db, sql, &user).await?;
    let Some(row) = rows.first() else {
        return Ok(());
    };
    let recipient = row.get("email").map(pyval::cstr).unwrap_or_default();
    let (doctype, name) = (text(st, "document_type"), text(st, "document_name"));
    // `get_email_header(doc)` stores its title in the document being inserted.
    if text(st, "email_header").is_empty() {
        let header = match text(st, "type").as_str() {
            "Mention" => format!("New Mention on {name}"),
            "Assignment" => format!("Assignment Update on {name}"),
            "Share" => format!("New Document Shared {name}"),
            _ => "New Notification".to_owned(),
        };
        st.doc.set("email_header", header);
    }
    let subject = text(st, "subject");
    let mut args = json!({
        "body_content": subject,
        "description": get(st, "email_content").to_json(),
    });
    let link = text(st, "link");
    if !link.is_empty() {
        args["doc_link"] = link.into();
    } else if !doctype.is_empty() && !name.is_empty() {
        let url = karat_core::urls::get_url_to_form(ctx, &doctype, Some(&name));
        args["doc_link"] = url.into();
        args["document_type"] = doctype.into();
        args["document_name"] = name.into();
    }
    let mail = SendMail {
        recipients: vec![recipient],
        subject: karat_core::html::strip_html(&subject),
        template: Some("new_notification".into()),
        args: args.as_object().cloned().unwrap_or_default(),
        header: Some(json!([text(st, "email_header"), "orange"])),
        ..SendMail::default()
    };
    karat_core::email::sendmail(ctx, mail).await?;
    Ok(())
}

/// `NotificationLog.after_insert()`.
async fn after_insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let for_user = pyval::cstr(&get(st, "for_user"));
    // `frappe.publish_realtime("notification", after_commit=True, user=self.for_user)`: message None -> `{}`.
    let msg = RealtimeMsg::new("notification", json!({})).user(for_user.as_str());
    karat_http::bridge::publish_realtime(ctx, msg, PublishMode::AfterCommit).await;
    set_notifications_as_unseen(ctx, &for_user).await?;
    let typ = pyval::cstr(&get(st, "type"));
    if is_email_notifications_enabled_for_type(ctx, &for_user, &typ).await?
        && karat_core::email::has_outgoing(ctx).await?
        && let Err(e) = send_email(ctx, st).await
    {
        if e.exc != ExcType::OutgoingEmailError {
            return Err(e);
        }
        let name = pyval::cstr(&get(st, "name"));
        let args = crate::error_log::LogErrorArgs {
            title: Some("Failed to send notification email"),
            reference_doctype: Some(DOCTYPE),
            reference_name: Some(&name),
            exc: Some(&e),
            ..crate::error_log::LogErrorArgs::default()
        };
        crate::error_log::log_error_with(ctx, args).await?;
    }
    Ok(())
}

impl DocController for NotificationLogController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::BeforeInsert => before_insert(ctx, st).await?,
                Event::AfterInsert => after_insert(ctx, st).await?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "NotificationLogController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// `_get_user_ids(user_emails)` (194-198):
/// `frappe.db.get_values("User", {"enabled": 1, "email": ("in", users)}, "name", pluck=True)`
/// (`order_by=DefaultOrderBy` = `sort_field`/`sort_order` of User: `creation DESC`), then filter with
/// `is_notifications_enabled`.
pub async fn get_user_ids(ctx: &mut Ctx, user_emails: &[String]) -> FrappeResult<Vec<String>> {
    if user_emails.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; user_emails.len()].join(", ");
    let sql = format!(
        "SELECT `name` FROM `tabUser` WHERE `enabled` = 1 AND `email` IN ({marks}) ORDER BY `creation` DESC"
    );
    let params: Vec<Value> = user_emails
        .iter()
        .map(|u| Value::from(u.as_str()))
        .collect();
    let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
    let mut out = Vec::new();
    for r in rows {
        let Some(name) = r.get("name").map(pyval::cstr) else {
            continue;
        };
        if is_notifications_enabled(ctx, &name).await? {
            out.push(name);
        }
    }
    Ok(out)
}

/// `make_notification_logs(doc, users)` (166-178): for each user from [`get_user_ids`], `frappe.new_doc("Notification
/// Log")`, `update(doc)`, `for_user`, insert (`ignore_permissions`) when `for_user != from_user` or the type is
/// self-notify. `dedupe_on` (`_notification_exists`) is not used by the ported frappe callers (assign, share,
/// mention): that key is rejected with a typed error when it appears.
pub async fn make_notification_logs(
    ctx: &mut Ctx,
    doc: &Map<String, Json>,
    users: &[String],
) -> FrappeResult<()> {
    if doc.contains_key("dedupe_on") {
        return Err(FrappeError::internal(
            "make_notification_logs: Karat callers do not use dedupe_on",
        ));
    }
    let typ = doc.get("type").and_then(Json::as_str).unwrap_or_default();
    let from_user = doc.get("from_user").cloned().unwrap_or(Json::Null);
    for user in get_user_ids(ctx, users).await? {
        let self_notify = SELF_NOTIFY_TYPES.contains(&typ);
        if from_user.as_str() == Some(user.as_str()) && !self_notify {
            continue;
        }
        let mut st = DocState::new_doc(ctx, DOCTYPE).await?;
        for (k, v) in doc {
            st.doc.set(k.as_str(), pyval::from_json(v));
        }
        st.doc.set("for_user", Value::from(user.as_str()));
        st.flags.ignore_permissions = true;
        crate::lifecycle::insert(ctx, &mut st).await?;
    }
    Ok(())
}

/// Job arguments (`kwargs` `{"doc": {...}, "users": [...]}`) for [`make_notification_logs`].
pub fn job_args(kwargs: &Map<String, Json>) -> FrappeResult<(Map<String, Json>, Vec<String>)> {
    let doc = match kwargs.get("doc") {
        Some(Json::Object(m)) => m.clone(),
        other => {
            return Err(FrappeError::internal(format!(
                "make_notification_logs: doc is not a dict: {other:?}"
            )));
        }
    };
    let users = match kwargs.get("users") {
        Some(Json::Array(items)) => items
            .iter()
            .filter_map(|u| u.as_str().map(str::to_owned))
            .collect(),
        Some(Json::String(s)) => crate::collab::notification::split_users(s),
        _ => Vec::new(),
    };
    Ok((doc, users))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_arguments() {
        let mut kw = Map::new();
        kw.insert("doc".into(), json!({"type": "Share"}));
        kw.insert("users".into(), json!(["a@x.com", "b@x.com"]));
        let (doc, users) = job_args(&kw).unwrap();
        assert_eq!(doc.get("type"), Some(&json!("Share")));
        assert_eq!(users, vec!["a@x.com".to_owned(), "b@x.com".to_owned()]);
        kw.insert("doc".into(), json!([]));
        assert!(job_args(&kw).is_err());
    }

    #[test]
    fn claimed_events() {
        assert_eq!(
            NotificationLogController.events(),
            &[Event::BeforeInsert, Event::AfterInsert]
        );
        assert!(SELF_NOTIFY_TYPES.contains(&"Alert"));
    }
}
