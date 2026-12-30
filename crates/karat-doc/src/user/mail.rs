//! User account emails (`user.py`): `_reset_password`, `password_reset_mail`, `send_welcome_mail_to_user`,
//! `send_login_mail`, and the "Security Alert" email.

use super::doc_name;
use crate::{DocState, pyval};
use karat_core::email::SendMail;
use karat_core::urls::{get_mail_url, get_site_url};
use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use serde_json::{Value as Json, json};

/// Wrapper for account emails that use the standard template.
pub const AUTH_WRAPPER: &str = "templates/emails/auth_email.html";

/// `_reset_password()`: a new reset key for the User. The key is only in the returned link; the DB stores its hash.
pub async fn reset_link(
    ctx: &mut Ctx,
    st: &mut DocState,
    password_expired: bool,
) -> FrappeResult<String> {
    let key = karat_core::random::generate_hash(56).map_err(FrappeError::internal)?;
    let hashed = karat_auth::session::hash_sid(&key);
    let now = Value::Datetime(ctx.now()?);
    for field in [
        ("reset_password_key", Value::Str(hashed)),
        ("last_reset_password_key_generated_on", now),
    ] {
        let opts = crate::lifecycle::DbSetOpts::default();
        crate::lifecycle::db_set(ctx, st, &[field], opts).await?;
    }
    let expired = if password_expired {
        "&password_expired=true"
    } else {
        ""
    };
    let uri = format!("/update-password?key={key}{expired}");
    Ok(get_site_url(ctx, Some(&uri)))
}

/// `_reset_password(send_email=True)`.
pub async fn send_password_reset(
    ctx: &mut Ctx,
    st: &mut DocState,
    password_expired: bool,
) -> FrappeResult<()> {
    let link = reset_link(ctx, st, password_expired).await?;
    let expiry = ctx
        .system_settings
        .get_int("reset_password_link_expiry_duration");
    let minutes = Some(expiry.div_euclid(60)).filter(|m| *m != 0);
    let mail = SendMail {
        subject: "Password Reset".into(),
        template: Some("password_reset".into()),
        email_template: template_setting(ctx, "reset_password_template"),
        now: true,
        ..SendMail::default()
    };
    let args = json!({"link": link, "expiry_minutes": minutes});
    send_login_mail(ctx, st, mail, args).await
}

/// `send_welcome_mail_to_user()`. The reset key is written even when the email fails.
pub async fn send_welcome(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let link = reset_link(ctx, st, false).await?;
    let default = crate::defaults::get_default(ctx, "site_name").await?;
    let site_name = crate::defaults::as_text(default.as_ref()).filter(|s| !s.is_empty());
    let site_name = site_name.or_else(|| {
        let name = ctx.site.config.str("site_name")?;
        Some(name.to_owned()).filter(|s| !s.is_empty())
    });
    let mail = SendMail {
        subject: match site_name {
            Some(name) => format!("Welcome to {name}"),
            None => "Complete Registration".into(),
        },
        template: Some("new_user".into()),
        email_template: template_setting(ctx, "welcome_email_template"),
        ..SendMail::default()
    };
    let app_name = brand_name(ctx).await?.unwrap_or_else(|| "Frappe".into());
    let args = json!({"link": link, "site_url": get_mail_url(ctx, None), "app_name": app_name});
    send_login_mail(ctx, st, mail, args).await
}

fn template_setting(ctx: &Ctx, field: &str) -> Option<String> {
    let name = ctx.system_settings.get_str(field)?;
    Some(name.to_owned()).filter(|n| !n.is_empty())
}

/// `send_login_mail(...)`: completes `mail` for an enabled User, then sends it after commit.
async fn send_login_mail(
    ctx: &mut Ctx,
    st: &DocState,
    mail: SendMail,
    add_args: Json,
) -> FrappeResult<()> {
    if !st.doc.get("enabled").is_some_and(pyval::truthy) {
        return Ok(());
    }
    let text = |field: &str| {
        let value = st.doc.get(field).filter(|v| pyval::truthy(v));
        value.map(pyval::cstr)
    };
    let first_name = text("first_name").or_else(|| text("last_name"));
    let created_by = crate::share::fullname(ctx, None).await?;
    let created_by = if created_by == "Guest" {
        "Administrator"
    } else {
        &created_by
    };
    let mut args = json!({
        "first_name": first_name.unwrap_or_else(|| "user".into()),
        "user": doc_name(st),
        "title": mail.subject,
        "login_url": get_mail_url(ctx, None),
        "created_by": created_by,
    });
    if let (Json::Object(args), Json::Object(add)) = (&mut args, add_args) {
        args.extend(add);
    }
    let builtin = mail.email_template.is_none();
    let mail = SendMail {
        recipients: text("email").into_iter().collect(),
        sender: mail_sender(ctx).await?,
        args: args.as_object().cloned().unwrap_or_default(),
        with_container: true,
        wrapper: builtin.then(|| AUTH_WRAPPER.into()),
        delayed: false,
        redact_message_after_send: true,
        ..mail
    };
    karat_core::email::sendmail(ctx, mail).await?;
    Ok(())
}

/// `get_brand_name()`: Website Settings, then System Settings `app_name`.
pub async fn brand_name(ctx: &mut Ctx) -> FrappeResult<Option<String>> {
    let website = karat_db::singles::get(&ctx.site, &mut ctx.db, "Website Settings").await?;
    let name = website.get_str("app_name").filter(|n| !n.is_empty());
    let name = name.or_else(|| {
        ctx.system_settings
            .get_str("app_name")
            .filter(|n| !n.is_empty())
    });
    Ok(name.map(str::to_owned))
}

/// `get_mail_sender()`: the session user as `Name <address>`. A standard user uses the default sender of the account.
async fn mail_sender(ctx: &mut Ctx) -> FrappeResult<Option<String>> {
    let user = ctx.user.clone();
    if super::is_standard_user(&user) {
        return Ok(Some(user));
    }
    let fullname = crate::share::fullname(ctx, Some(&user)).await?;
    let email = email_of(ctx, &user).await?.filter(|e| !e.is_empty());
    let email = email.or_else(|| user.contains('@').then_some(user));
    Ok(email.map(|email| format_address(&fullname, &email)))
}

/// `formataddr((name, address))` without RFC 2047 encoding.
fn format_address(name: &str, address: &str) -> String {
    if name.is_empty() {
        return address.to_owned();
    }
    if !name.contains(|c| "()<>@,:;\".[]\\".contains(c)) {
        return format!("{name} <{address}>");
    }
    let name = name.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{name}\" <{address}>")
}

/// `frappe.db.get_value("User", user, "email")`.
async fn email_of(ctx: &mut Ctx, user: &str) -> FrappeResult<Option<String>> {
    let sql = "SELECT `email` FROM `tabUser` WHERE `name` = ?";
    let rows = karat_db::sql(&mut ctx.db, sql, &[Value::from(user)]).await?;
    let email = rows.first().and_then(|r| r.get("email"));
    Ok(email.filter(|v| !v.is_null()).map(pyval::cstr))
}

/// `frappe.db.exists("Email Account", {"default_outgoing": 1, "awaiting_password": 0})`.
async fn outgoing_account_exists(ctx: &mut Ctx) -> FrappeResult<bool> {
    let sql = "SELECT `name` FROM `tabEmail Account` WHERE `default_outgoing` = 1 \
               AND `awaiting_password` = 0 LIMIT 1";
    Ok(!karat_db::sql(&mut ctx.db, sql, &[]).await?.is_empty())
}

/// Warning email to `user` when there is a default outgoing Email Account.
pub async fn send_security_alert(
    ctx: &mut Ctx,
    user: &str,
    subject: &str,
    message: String,
) -> FrappeResult<()> {
    if !outgoing_account_exists(ctx).await? {
        return Ok(());
    }
    let mail = SendMail {
        recipients: email_of(ctx, user).await?.into_iter().collect(),
        subject: subject.into(),
        message: Some(message),
        ..SendMail::default()
    };
    karat_core::email::sendmail(ctx, mail).await?;
    Ok(())
}

/// Guard for the Email Queue insert (S-DOC-08), for paths that send an email after a commit in the middle.
pub async fn precheck(ctx: &mut Ctx) -> FrappeResult<()> {
    if !ctx.site.config.truthy("mail_server") && !outgoing_account_exists(ctx).await? {
        return Ok(());
    }
    let meta = karat_meta::get_meta(ctx, "Email Queue").await?;
    crate::guard::precheck_save(ctx, &meta, crate::controller::Use::InternalInsert).await
}

#[cfg(test)]
mod tests {
    use super::format_address;

    /// Values from CPython 3.10 `str(make_header(decode_header(formataddr((name, "a@b.c")))))`.
    #[test]
    fn address_with_name() {
        for (name, want) in [
            ("", "a@b.c"),
            ("Jane Doe", "Jane Doe <a@b.c>"),
            ("Doe, Jane", "\"Doe, Jane\" <a@b.c>"),
            (r#"J "x\y" D"#, r#""J \"x\\y\" D" <a@b.c>"#),
            ("Jöhn", "Jöhn <a@b.c>"),
        ] {
            assert_eq!(format_address(name, "a@b.c"), want);
        }
    }
}
