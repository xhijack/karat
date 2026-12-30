//! Authentication Activity Log (FR-AUTH-1, M2-D17; docs/m2/auth.md 2.4): port of
//! `core/doctype/activity_log/feed.py:login_feed`, `logout_feed`, `activity_log.py:add_authentication_log`, and
//! `utils/__init__.py:get_fullname`.
//!
//! The insert of the Activity Log document lives in `karat-doc` (which depends on this crate), so it goes through the
//! [`karat_http::AuthEvents`] bridge that `karat-cli` installs (M2-D7). The document owner is `ctx.user` at call time;
//! the commit rules belong to the caller (`LoginManager.fail` commits by itself, `delete_session` commits, a successful
//! login joins the request transaction).

use karat_core::{Ctx, FrappeResult, GUEST, Value};
use karat_http::AuthLog;

/// `frappe.bold(text)`.
pub fn bold(text: &str) -> String {
    format!("<strong>{text}</strong>")
}

/// `" ".join(filter(None, [first_name, last_name])) or user` (`utils/__init__.py:get_fullname`): a missing User
/// row gives `user` as is. An empty `user` is used as is (callers on the auth path always
/// send a name; upstream replaces `None` with `frappe.session.user`).
pub async fn get_fullname(ctx: &mut Ctx, user: &str) -> FrappeResult<String> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `first_name`, `last_name` from `tabUser` where `name` = ? limit 1",
        &[Value::from(user)],
    )
    .await?;
    let Some(row) = rows.into_iter().next() else {
        return Ok(user.to_owned());
    };
    let part = |k: &str| match row.get(k) {
        Some(Value::Str(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    };
    let joined = [part("first_name"), part("last_name")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    Ok(if joined.is_empty() {
        user.to_owned()
    } else {
        joined
    })
}

/// `activity_log.add_authentication_log(subject, user, operation, status)` through [`karat_http::AuthEvents`].
/// Without an installed bridge (tests that do not use `karat-cli`) nothing is written: the composition of `karat serve`
/// always installs it (tested in `karat-cli`).
pub async fn add_authentication_log(
    ctx: &mut Ctx,
    subject: &str,
    user: &str,
    operation: &str,
    status: &str,
) -> FrappeResult<()> {
    let Some(events) = karat_http::bridge::auth_events(ctx) else {
        tracing::warn!(
            subject,
            user,
            "AuthEvents is not installed, Activity Log is not written"
        );
        return Ok(());
    };
    events
        .add_authentication_log(
            ctx,
            AuthLog {
                subject,
                user,
                operation,
                status,
            },
        )
        .await
}

/// `feed.login_feed(login_manager)`: the `on_session_creation` hook, except for Guest.
pub async fn login_feed(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    if user == GUEST {
        return Ok(());
    }
    let subject = format!("{} logged in", get_fullname(ctx, user).await?);
    add_authentication_log(ctx, &subject, user, "Login", "Success").await
}

/// D-4 precheck of [`login_feed`] without side effects (K-M5-75, rule K-M5-70; review G4 G4B-2 b): the save guard of
/// Activity Log through [`karat_http::AuthEvents::precheck_authentication_log`], except for Guest. `login_feed` runs in
/// `on_session_creation` after the `Session.start` commit, so that guard (Notification/Webhook/... on Activity Log,
/// global non-standard User Type; S-DOC-08) is checked before the commit so that a 501 does not leave an orphan
/// session.
pub async fn login_feed_d4_precheck(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    if user == GUEST {
        return Ok(());
    }
    match karat_http::bridge::auth_events(ctx) {
        Some(events) => events.precheck_authentication_log(ctx).await,
        None => Ok(()),
    }
}

/// `feed.logout_feed(user, reason)`: except for an empty user or Guest.
pub async fn logout_feed(ctx: &mut Ctx, user: Option<&str>, reason: &str) -> FrappeResult<()> {
    let Some(user) = user.filter(|u| !u.is_empty() && *u != GUEST) else {
        return Ok(());
    };
    let subject = logout_subject(&get_fullname(ctx, user).await?, reason);
    add_authentication_log(ctx, &subject, user, "Logout", "Success").await
}

/// `_("{0} logged out: {1}").format(get_fullname(user), frappe.bold(reason))`.
pub fn logout_subject(full_name: &str, reason: &str) -> String {
    format!("{full_name} logged out: {}", bold(reason))
}

/// `LoginManager.fail`: an empty `user` becomes `_("Unknown User")`.
pub fn failed_login_user(user: Option<&str>) -> &str {
    user.filter(|u| !u.is_empty()).unwrap_or("Unknown User")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subject_feed() {
        assert_eq!(
            logout_subject("User Terbatas", "User Manually Logged Out"),
            "User Terbatas logged out: <strong>User Manually Logged Out</strong>"
        );
        assert_eq!(failed_login_user(None), "Unknown User");
        assert_eq!(failed_login_user(Some("")), "Unknown User");
        assert_eq!(failed_login_user(Some("x@y")), "x@y");
    }
}
