//! Authentication Activity Log (FR-AUTH-1, M2-D7, M2-D17): implementation of [`karat_http::AuthEvents`] for
//! `core/doctype/activity_log/activity_log.py:add_authentication_log` = `frappe.get_doc({doctype: "Activity Log",
//! user, status, subject, operation}).insert(ignore_permissions=True, ignore_links=True)`.
//!
//! A small port of the `ActivityLog` controller: `before_insert` (`full_name = strip_html(get_fullname(user))`) and
//! `validate` (`set_status` only for references, `set_timeline_doc` without a reference changes nothing,
//! `set_ip_address` for Login/Logout operations). The `Document.insert` steps that matter for this DocType run in
//! the upstream order: `_set_defaults` (`new_doc` template), `set_user_and_timestamp` (owner = session user, NULL
//! when the session has no user yet), `set_new_name` (hash), `_validate` (mandatory, data, select, sanitising,
//! length), `db_insert`. The fail-closed guard `guard::check_save` (Notification, Webhook, custom doc_events)
//! applies, and a DocType Event Server Script on Activity Log is answered with 403 at its event
//! ([`crate::server_script::doc_event_gate`], because this path does not go through `run_method`). `ignore_links`
//! and `ignore_permissions` skip the link and permission checks; Activity Log is in `log_types`, so
//! `follow_document` does not apply. The commit rules belong to the caller (`karat-auth`).

use crate::controller::Use;
use crate::server_script::doc_event_gate;
use crate::{DocState, defaults, guard, validate};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use karat_http::{AuthEvents, AuthLog};

/// The `AuthEvents` bridge that `karat-cli` registers.
#[derive(Debug, Default, Clone, Copy)]
pub struct ActivityLogEvents;

impl AuthEvents for ActivityLogEvents {
    fn add_authentication_log<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        log: AuthLog<'a>,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(add_authentication_log(ctx, log))
    }

    fn precheck_authentication_log<'a>(
        &'a self,
        ctx: &'a mut Ctx,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(precheck_authentication_log(ctx))
    }
}

/// Guard pre-check of [`add_authentication_log`] without a document (K-M5-75, rule K-M5-70): controller status
/// `InternalInsert`, active automation configuration on Activity Log (all sources in `guard::GUARD_SQL`, including
/// the global non-standard User Type), and Server Scripts on its insert events, same as the real path. Called by
/// `karat-auth` through [`karat_http::AuthEvents::precheck_authentication_log`] before the commit of
/// `Session.start`, so that a 501 from the `login_feed` guard leaves no orphan session.
pub async fn precheck_authentication_log(ctx: &mut Ctx) -> FrappeResult<()> {
    let meta = karat_meta::get_meta(ctx, "Activity Log")
        .await
        .map_err(FrappeError::from)?;
    guard::precheck_save(ctx, &meta, Use::InternalInsert).await
}

/// Text that `sanitize_html` (nh3 with the tags Frappe allows) leaves unchanged: except for `<strong>`/`</strong>`
/// pairs (an allowed tag without attributes, from `frappe.bold`), it has no `<`, `>`, `&`, or NBSP
/// that the serializer would escape.
pub fn sanitize_invariant(text: &str) -> bool {
    let rest = text.replace("<strong>", "").replace("</strong>", "");
    text.matches("<strong>").count() == text.matches("</strong>").count()
        && !rest.contains(['<', '>', '&', '\u{a0}'])
}

/// Insert one Activity Log document in the request transaction.
pub async fn add_authentication_log(ctx: &mut Ctx, log: AuthLog<'_>) -> FrappeResult<()> {
    let mut st = DocState::new_doc(ctx, "Activity Log").await?;
    let meta = st.metas.parent.clone();
    let metas = st.metas.clone();
    guard::check_save(ctx, &metas, Use::InternalInsert).await?;
    st.flags.ignore_permissions = true;
    st.flags.ignore_links = true;
    st.doc.set("user", Value::from(log.user));
    st.doc.set("status", Value::from(log.status));
    st.doc.set("subject", Value::from(log.subject));
    if !log.operation.is_empty() {
        st.doc.set("operation", Value::from(log.operation));
    }
    // set_user_and_timestamp: frappe.session.user None (resume of an expired session) -> owner/modified_by NULL.
    let session_user = if ctx.user.is_empty() {
        Value::Null
    } else {
        Value::from(ctx.user.as_str())
    };
    let now = defaults::now_str(ctx)?;
    st.doc.set("modified", Value::Str(now.clone()));
    st.doc.set("modified_by", session_user.clone());
    st.doc.set("creation", Value::Str(now));
    st.doc.set("owner", session_user);
    st.doc.set("docstatus", Value::Int(0));
    st.doc.set("idx", Value::Int(0));
    // before_insert.
    let full_name = karat_auth::feed::get_fullname(ctx, log.user).await?;
    st.doc.set(
        "full_name",
        Value::Str(karat_core::html::strip_html(&full_name)),
    );
    doc_event_gate(ctx, "Activity Log", "before_insert").await?;
    // set_new_name: empty autoname -> hash (Activity Log is in log_types, without Document Naming Rule).
    crate::naming::set_new_name(ctx, &mut st.doc, &meta).await?;
    // validate: set_ip_address.
    doc_event_gate(ctx, "Activity Log", "before_validate").await?;
    if matches!(log.operation, "Login" | "Logout") {
        let ip = ctx.request_ip.clone().map_or(Value::Null, Value::Str);
        st.doc.set("ip_address", ip);
    }
    doc_event_gate(ctx, "Activity Log", "validate").await?;
    // _validate.
    st.flags.in_insert = true;
    validate::validate_mandatory(ctx, &st)?;
    validate::validate_data_fields(&st)?;
    validate::validate_selects(ctx, &mut st)?;
    // _sanitize_content: the logout_feed subject (`frappe.bold`) is not changed by sanitize_html; other values are
    // sanitised as in savedocs (M3 S10).
    let subject = log.subject;
    if sanitize_invariant(subject) {
        st.doc.set("subject", Value::from(""));
        validate::sanitize_content(&mut st)?;
        st.doc.set("subject", Value::from(subject));
    } else {
        validate::sanitize_content(&mut st)?;
    }
    validate::validate_length(ctx, &st)?;
    for f in karat_core::model::OPTIONAL_FIELDS {
        st.doc.set(f, Value::Null);
    }
    st.flags.in_insert = false;
    crate::db::db_insert(ctx, &mut st.doc, &meta).await?;
    doc_event_gate(ctx, "Activity Log", "after_insert").await?;
    doc_event_gate(ctx, "Activity Log", "on_update").await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logout_subject_unchanged_by_sanitization() {
        assert!(sanitize_invariant(
            "User Terbatas logged out: <strong>User Manually Logged Out</strong>"
        ));
        assert!(sanitize_invariant("Invalid login credentials"));
        assert!(!sanitize_invariant("A & B logged out: <strong>x</strong>"));
        assert!(!sanitize_invariant("<b>x</b> logged in"));
        assert!(!sanitize_invariant("<strong>x"));
    }
}
