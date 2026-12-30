//! Hooks after a User save: `after_insert` (228-231), `on_update` (341-380), `send_password_notification` (492-521),
//! and `set_new_password` (407-443) (`frappe/core/doctype/user/user.py`). Their emails are in [`super::mail`].
//!
//! Without an outgoing Email Account, `frappe.sendmail` raises `OutgoingEmailError`; `send_password_notification`
//! catches it (an alert and the Error Log "Unable to send new password notification" with Karat-style `error` content,
//! extension of DEV-37).

use super::{EMAIL_SENT_KEY, NEW_PASSWORD_KEY, doc_name, is_standard_user, mail, save_flags};
use crate::{DocState, pyval};
use karat_core::jobs::EnqueueRequest;
use karat_core::messages::MsgPrint;
use karat_core::{Ctx, ExcType, FrappeResult, Value};
use serde_json::{Map, Value as Json, json};

/// User fields that the `create_contact` job reads.
pub const CONTACT_FIELDS: [&str; 7] = [
    "name",
    "email",
    "first_name",
    "last_name",
    "gender",
    "phone",
    "mobile_no",
];

/// `frappe.cache` key of the user mention list (`desk/search.py:get_names_for_mentions` 570; G3C-3, K-M5-50).
pub const USERS_FOR_MENTIONS_KEY: &str = "users_for_mentions";

/// Path job `frappe.core.doctype.user.user.create_contact`.
pub const CREATE_CONTACT: &str = "frappe.core.doctype.user.user.create_contact";

/// `after_insert`: `create_notification_settings(self.name)`, `frappe.cache.delete_key("users_for_mentions")` and
/// `delete_key("enabled_users")`.
pub async fn after_insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let name = doc_name(st);
    crate::notification_settings::create_notification_settings(ctx, &name).await?;
    delete_keys(ctx, &[USERS_FOR_MENTIONS_KEY, "enabled_users"]).await
}

/// `frappe.cache.delete_key(k)` for a site key (Redis unreachable: the error is passed on, as for other caches),
/// repeated after commit and after rollback (M5-D11 a; G3C-3, K-M5-50): `users_for_mentions` is read again and stored
/// without a TTL by `get_names_for_mentions` (`karat-desk` `search/mentions.rs`), so another process that fills it
/// between this drop and the commit must not leave the old list behind.
async fn delete_keys(ctx: &mut Ctx, keys: &[&str]) -> FrappeResult<()> {
    crate::cache_keys::delete(ctx, keys).await
}

/// Key prefix of the B7 user info cache (`karat_auth::user`, the equivalent of `document_cache::User::<name>`); checked
/// by the test `user_info_cache_key_matches_karat_auth`.
const USER_INFO_CACHE_PREFIX: &str = "karat:user_info:v1::";

/// `Document.clear_cache()` for User (`model/document.py:clear_document_cache`, run by
/// `run_post_save_methods`): the B7 user info cache is dropped now and again after commit and after rollback
/// (`clear_in_redis` is registered for `after_commit`/`after_rollback`).
async fn clear_document_cache(ctx: &mut Ctx, name: &str) {
    karat_auth::user::clear_user_info_cache(&ctx.site.cache, Some(name)).await;
    let key = format!("{USER_INFO_CACHE_PREFIX}{name}");
    crate::cache_keys::repeat(ctx, &[key.as_str()]);
}

/// `User.on_update` (341-380), upstream order.
pub async fn on_update(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let name = doc_name(st);
    share_with_self(ctx, &name).await?;
    // `clear_notifications(user=self.name)` + `frappe.clear_cache(user=self.name)`: `clear_user_cache` covers
    // both and repeats them after commit/rollback (M5-D11 a).
    karat_auth::session::clear_user_cache(ctx, &name).await?;
    clear_document_cache(ctx, &name).await;
    let new_password = st
        .doc
        .get(NEW_PASSWORD_KEY)
        .cloned()
        .filter(pyval::truthy)
        .map(|v| pyval::cstr(&v));
    send_password_notification(ctx, st, new_password.as_deref()).await?;
    st.doc.set(NEW_PASSWORD_KEY, Value::Null);
    enqueue_create_contact(ctx, st).await?;

    if let Some(tz) = st.doc.get("time_zone").cloned().filter(pyval::truthy) {
        crate::defaults::set_default(ctx, "time_zone", &tz, &name, None).await?;
    }
    if st.has_value_changed("language") {
        set_locale_defaults(ctx, st, &name).await?;
    }
    if st.has_value_changed("enabled") {
        delete_keys(ctx, &[USERS_FOR_MENTIONS_KEY, "enabled_users"]).await?;
    } else if st.has_value_changed("allowed_in_mentions") || st.has_value_changed("user_type") {
        delete_keys(ctx, &[USERS_FOR_MENTIONS_KEY]).await?;
    }
    if st.has_value_changed("user_type") {
        karat_auth::session::clear_sessions(ctx, &name, false, true).await?;
    }
    ensure_active_sessions(ctx, st).await
}

/// `cached_property active_sessions` (160-195) for a document that was not loaded through `get_doc` (insert or `save`
/// from a dict): upstream computes it when it is first read, i.e. in `as_dict()` of the response after `on_update`;
/// Karat computes it at the end of `on_update` with the same [`crate::virtuals`] provider as `load::get_doc_by` (after
/// the `clear_sessions` above, so the result is the same). A loaded document already carries its rows.
async fn ensure_active_sessions(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    const FIELD: &str = "active_sessions";
    if st.doc.children.contains_key(FIELD) {
        return Ok(());
    }
    let Some(provider) = crate::virtuals::registry().get_child(super::DOCTYPE, FIELD) else {
        return Ok(());
    };
    let meta = st.metas.parent.clone();
    let Some(child_doctype) = meta
        .table_fields(true)
        .into_iter()
        .find(|df| df.fieldname() == Some(FIELD))
        .and_then(|df| df.options().map(str::to_owned))
    else {
        return Ok(());
    };
    let child_meta = st.metas.meta_of(&child_doctype)?.clone();
    let parent_value = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let rows = provider(ctx, &st.doc).await?;
    let mut children = Vec::with_capacity(rows.len());
    for mut child in rows {
        child.doctype.clone_from(&child_doctype);
        crate::load::init_valid_columns(&mut child, &child_meta);
        crate::child::adopt(&mut child, parent_value.clone(), &meta.name, FIELD)?;
        crate::child::push_row(&mut children, child);
    }
    st.doc.children.insert(FIELD.to_owned(), children);
    Ok(())
}

/// `share_with_self` (484-490): not in `STANDARD_USERS` -> `frappe.share.add_docshare(doctype, name, name, write=1,
/// share=1, flags={"ignore_share_permission": True})`.
async fn share_with_self(ctx: &mut Ctx, name: &str) -> FrappeResult<()> {
    if is_standard_user(name) {
        return Ok(());
    }
    crate::share::add_docshare(
        ctx,
        super::DOCTYPE,
        name,
        Some(name),
        crate::share::DocShareArgs {
            read: true,
            write: true,
            share: true,
            ..crate::share::DocShareArgs::default()
        },
        true,
    )
    .await?;
    Ok(())
}

/// `has_value_changed("language")`: Language set -> `set_default` per user for each of `date_format`, `time_format`,
/// `number_format`, `first_day_of_the_week` that is truthy in the Language document; empty -> `clear_default(key,
/// parent=name)`.
async fn set_locale_defaults(ctx: &mut Ctx, st: &DocState, name: &str) -> FrappeResult<()> {
    const KEYS: [&str; 4] = [
        "date_format",
        "time_format",
        "number_format",
        "first_day_of_the_week",
    ];
    match st.doc.get("language").cloned().filter(pyval::truthy) {
        Some(lang) => {
            let Some(loaded) = crate::load::get_doc_by(ctx, "Language", &lang, false).await? else {
                return Err(crate::load::not_found(ctx, "Language", &pyval::cstr(&lang)));
            };
            for key in KEYS {
                if let Some(v) = loaded.doc.get(key).cloned().filter(pyval::truthy) {
                    crate::defaults::set_default(ctx, key, &v, name, None).await?;
                }
            }
        }
        None => {
            for key in KEYS {
                crate::defaults::clear_default(
                    ctx,
                    crate::defaults::ClearDefault {
                        key: Some(key),
                        parent: Some(name),
                        ..crate::defaults::ClearDefault::default()
                    },
                )
                .await?;
            }
        }
    }
    Ok(())
}

/// `frappe.enqueue("frappe.core.doctype.user.user.create_contact", user=self, ignore_mandatory=True, now=False,
/// enqueue_after_commit=True)` (`default` queue). RQ pickles the document object; Karat sends the fields that
/// `create_contact` reads (`user.py` 1626-1700: `name`, `email`, `first_name`, `last_name`, `gender`, `phone`,
/// `mobile_no`), not `as_dict()`: a new User from a dict has not computed the virtual child `active_sessions` yet, and
/// `as_dict` of such a document is D-4 (registry row S-DOC-16).
async fn enqueue_create_contact(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let mut user = Map::new();
    for f in CONTACT_FIELDS {
        let v = st.doc.get(f).cloned().unwrap_or(Value::Null);
        user.insert(f.to_owned(), v.to_json());
    }
    let mut req = EnqueueRequest::new(CREATE_CONTACT);
    req.enqueue_after_commit = true;
    let mut kwargs = Map::new();
    kwargs.insert("user".into(), Json::Object(user));
    kwargs.insert("ignore_mandatory".into(), Json::Bool(true));
    req.kwargs = kwargs;
    ctx.enqueue(req).await?;
    Ok(())
}

/// `send_password_notification(new_password)` (492-521). An `OutgoingEmailError` from the email path is caught:
/// `clear_last_message()`, an alert, `self.log_error("Unable to send new password notification")`.
async fn send_password_notification(
    ctx: &mut Ctx,
    st: &mut DocState,
    new_password: Option<&str>,
) -> FrappeResult<()> {
    let res = send_password_notification_inner(ctx, st, new_password).await;
    match res {
        Err(e) if e.exc == ExcType::OutgoingEmailError => {
            ctx.clear_last_message();
            let msg = "Please setup default outgoing Email Account from Settings > Email Account";
            ctx.msgprint(MsgPrint::new(msg).alert())?;
            let name = doc_name(st);
            crate::error_log::log_error_with(
                ctx,
                crate::error_log::LogErrorArgs {
                    title: Some("Unable to send new password notification"),
                    reference_doctype: Some(super::DOCTYPE),
                    reference_name: Some(&name),
                    exc: Some(&e),
                    ..crate::error_log::LogErrorArgs::default()
                },
            )
            .await?;
            Ok(())
        }
        other => other,
    }
}

async fn send_password_notification_inner(
    ctx: &mut Ctx,
    st: &mut DocState,
    new_password: Option<&str>,
) -> FrappeResult<()> {
    let name = doc_name(st);
    if !st.flags.in_insert {
        return set_new_password(ctx, st, new_password).await;
    }
    if is_standard_user(&name) {
        return Ok(());
    }
    let flags = save_flags(ctx);
    let send = st.doc.get("send_welcome_email").map_or(0, crate::num::cint) != 0;
    let welcome = !flags.no_welcome_mail && send && !crate::dispatch::doc_flag(st, EMAIL_SENT_KEY);
    if let Some(pwd) = new_password {
        // K-M5-52: the Email Queue guard is checked before `_update_password` (a commit in the middle by
        // `clear_sessions` when tabSessions still holds a session under this user name).
        if welcome {
            mail::precheck(ctx).await?;
        }
        let logout_all = st.doc.get("logout_all_sessions").is_some_and(pyval::truthy);
        karat_auth::password::update_password(ctx, &name, pwd, logout_all).await?;
    }
    if welcome {
        mail::send_welcome(ctx, st).await?;
        st.doc.set(EMAIL_SENT_KEY, Value::Int(1));
        if ctx.user != "Guest" {
            ctx.msgprint(MsgPrint::new("Welcome email sent"))?;
        }
    }
    Ok(())
}

/// `set_new_password(new_password)` (407-443): a new password on update -> `_update_password(...,
/// logout_all_sessions=self.logout_all_sessions)`; changed by someone else -> `enqueue_create_notification` Alert
/// "Your password was changed by {fullname}"; an outgoing Email Account exists -> the "Security Alert" email.
async fn set_new_password(
    ctx: &mut Ctx,
    st: &DocState,
    new_password: Option<&str>,
) -> FrappeResult<()> {
    let Some(pwd) = new_password else {
        return Ok(());
    };
    if st.flags.in_insert {
        return Ok(());
    }
    let name = doc_name(st);
    // G3B-2 (K-M5-52): `User.validate` has already checked this guard; repeated before `_update_password` (a commit in
    // the middle by `clear_sessions`) for paths that do not go through `validate`.
    mail::precheck(ctx).await?;
    let logout_all = st.doc.get("logout_all_sessions").is_some_and(pyval::truthy);
    karat_auth::password::update_password(ctx, &name, pwd, logout_all).await?;
    if ctx.user != name {
        let session_user = ctx.user.clone();
        let fullname = crate::share::fullname(ctx, Some(&session_user)).await?;
        let doc = json!({
            "type": "Alert",
            "document_type": "User",
            "document_name": name,
            "from_user": session_user,
            "subject": format!("Your password was changed by {fullname}"),
        });
        crate::collab::notification::enqueue_create_notification(
            ctx,
            std::slice::from_ref(&name),
            &doc,
        )
        .await?;
    }
    let message = "Your password has been changed and you might have been logged out of all systems.<br>\
                   Please contact the Administrator for further assistance.";
    let subject = "Security Alert: Your password has been changed.";
    mail::send_security_alert(ctx, &name, subject, message.into()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The user info cache key that is repeated after commit/rollback is the same as the key of `karat_auth::user`.
    #[tokio::test]
    async fn user_info_cache_key_matches_karat_auth() {
        let cache = karat_core::cache::SiteCache::memory("karat_test_s17_key");
        let key = format!("{USER_INFO_CACHE_PREFIX}u@example.com");
        cache.set(&key, &json!({"x": 1}), None).await.unwrap();
        karat_auth::user::clear_user_info_cache(&cache, Some("u@example.com")).await;
        assert_eq!(cache.get::<Json>(&key).await.unwrap(), None);
    }
}
