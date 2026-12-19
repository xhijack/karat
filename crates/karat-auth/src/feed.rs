//! Activity Log autentikasi (FR-AUTH-1, M2-D17; docs/m2/auth.md 2.4): port
//! `core/doctype/activity_log/feed.py:login_feed`, `logout_feed`, `activity_log.py:add_authentication_log`, dan
//! `utils/__init__.py:get_fullname`.
//!
//! Insert dokumen Activity Log ada di `karat-doc` (yang bergantung pada crate ini), jadi lewat jembatan
//! [`karat_http::AuthEvents`] yang dipasang `karat-cli` (M2-D7). Pemilik dokumen = `ctx.user` saat dipanggil;
//! aturan commit milik pemanggil (`LoginManager.fail` commit sendiri, `delete_session` commit, login sukses ikut
//! transaksi request).

use karat_core::{Ctx, FrappeResult, GUEST, Value};
use karat_http::AuthLog;

/// `frappe.bold(text)`.
pub fn bold(text: &str) -> String {
    format!("<strong>{text}</strong>")
}

/// `" ".join(filter(None, [first_name, last_name])) or user` (`utils/__init__.py:get_fullname`): baris User
/// yang tidak ada memberi `user` apa adanya. `user` kosong dipakai apa adanya (pemanggil di jalur auth selalu
/// mengirim nama; upstream mengganti `None` dengan `frappe.session.user`).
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

/// `activity_log.add_authentication_log(subject, user, operation, status)` lewat [`karat_http::AuthEvents`].
/// Tanpa jembatan terpasang (uji yang tidak memakai `karat-cli`), tidak ada yang ditulis: komposisi `karat serve`
/// selalu memasangnya (diuji di `karat-cli`).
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
            "AuthEvents tidak terpasang, Activity Log tidak ditulis"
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

/// `feed.login_feed(login_manager)`: hook `on_session_creation`, kecuali Guest.
pub async fn login_feed(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    if user == GUEST {
        return Ok(());
    }
    let subject = format!("{} logged in", get_fullname(ctx, user).await?);
    add_authentication_log(ctx, &subject, user, "Login", "Success").await
}

/// Prapemeriksaan D-4 [`login_feed`] tanpa efek samping (K-M5-75, aturan K-M5-70; review G4 G4B-2 b): pagar simpan
/// Activity Log lewat [`karat_http::AuthEvents::precheck_authentication_log`], kecuali Guest. `login_feed` berjalan di
/// `on_session_creation` sesudah commit `Session.start`, jadi pagar itu (Notification/Webhook/... atas Activity Log,
/// User Type non-standar global; S-DOC-08) diperiksa sebelum commit supaya 501 tidak meninggalkan sesi yatim.
pub async fn login_feed_d4_precheck(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    if user == GUEST {
        return Ok(());
    }
    match karat_http::bridge::auth_events(ctx) {
        Some(events) => events.precheck_authentication_log(ctx).await,
        None => Ok(()),
    }
}

/// `feed.logout_feed(user, reason)`: kecuali user kosong atau Guest.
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

/// `LoginManager.fail`: `user` kosong menjadi `_("Unknown User")`.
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
