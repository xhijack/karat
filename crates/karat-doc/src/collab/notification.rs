//! The sender side of `frappe/desk/doctype/notification_log/notification_log.py` (M5 S14, M5-D9 a, M5-D13):
//! `enqueue_create_notification` puts the job `make_notification_logs` on the `default` queue after the commit
//! (`frappe.enqueue(..., enqueue_after_commit=not frappe.in_test)`), through [`Ctx::enqueue`] (Inline or
//! Redis queue, `KARAT_JOBS_BACKEND`). The job handler [`make_notification_logs`] is registered by `karat-desk`
//! (`timeline::register`, `Registry::job`).

use karat_core::jobs::EnqueueRequest;
use karat_core::{Ctx, FrappeResult};
use serde_json::{Map, Value as Json};

/// Path job upstream (`notification_log.py:make_notification_logs`).
pub const MAKE_NOTIFICATION_LOGS: &str =
    "frappe.desk.doctype.notification_log.notification_log.make_notification_logs";

/// `enqueue_create_notification(users, doc, dedupe_on=None)` (`notification_log.py` 133-163) for a list of users
/// (the comma-separated str form is split by the caller through [`split_users`]): `users = list(set(users))`, then
/// `frappe.enqueue(make_notification_logs, doc=doc, users=users,
/// enqueue_after_commit=True)`. Returns early while an app is being installed (`frappe.flags.in_install`): a fresh
/// installation needs no notifications.
pub async fn enqueue_create_notification(
    ctx: &mut Ctx,
    users: &[String],
    doc: &Json,
) -> FrappeResult<()> {
    if ctx.flags.in_install.is_some() {
        return Ok(());
    }
    let mut unique: Vec<String> = Vec::new();
    for u in users {
        if !unique.contains(u) {
            unique.push(u.clone());
        }
    }
    let mut req = EnqueueRequest::new(MAKE_NOTIFICATION_LOGS);
    req.enqueue_after_commit = true;
    let mut kwargs = Map::new();
    kwargs.insert("doc".to_owned(), doc.clone());
    kwargs.insert(
        "users".to_owned(),
        Json::Array(unique.into_iter().map(Json::String).collect()),
    );
    req.kwargs = kwargs;
    ctx.enqueue(req).await?;
    Ok(())
}

/// `users` str: `[user.strip() for user in users.split(",") if user.strip()]`.
pub fn split_users(users: &str) -> Vec<String> {
    users
        .split(',')
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_users_drops_empty_and_spaces() {
        assert_eq!(
            split_users(" a@x.com, ,b@x.com,"),
            vec!["a@x.com".to_owned(), "b@x.com".to_owned()]
        );
        assert!(split_users("").is_empty());
    }
}
