//! Activity Log autentikasi (FR-AUTH-1, M2-D7, M2-D17): implementasi [`karat_http::AuthEvents`] untuk
//! `core/doctype/activity_log/activity_log.py:add_authentication_log` = `frappe.get_doc({doctype: "Activity Log",
//! user, status, subject, operation}).insert(ignore_permissions=True, ignore_links=True)`.
//!
//! Controller `ActivityLog` di-port kecil: `before_insert` (`full_name = strip_html(get_fullname(user))`) dan
//! `validate` (`set_status` hanya untuk referensi, `set_timeline_doc` tanpa referensi tidak mengubah apa pun,
//! `set_ip_address` untuk operasi Login/Logout). Langkah `Document.insert` yang relevan untuk DocType ini dijalankan
//! berurutan seperti upstream: `_set_defaults` (template `new_doc`), `set_user_and_timestamp` (owner = user sesi,
//! NULL bila sesi belum punya user), `set_new_name` (hash), `_validate` (mandatory, data, select, sanitasi, panjang),
//! `db_insert`. Pagar fail-closed `guard::check_save` (Notification, Webhook, Server Script, doc_events khusus)
//! berlaku. `ignore_links` dan `ignore_permissions` melewati cek link dan permission; Activity Log termasuk
//! `log_types`, jadi `follow_document` tidak berlaku. Aturan commit milik pemanggil (`karat-auth`).

use crate::controller::Use;
use crate::{DocState, defaults, guard, validate};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use karat_http::{AuthEvents, AuthLog};

/// Jembatan `AuthEvents` yang didaftarkan `karat-cli`.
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

/// Prapemeriksaan pagar [`add_authentication_log`] tanpa dokumen (K-M5-75, aturan K-M5-70): status controller
/// `InternalInsert` dan konfigurasi otomasi aktif atas Activity Log (semua sumber `guard::GUARD_SQL`, termasuk User
/// Type non-standar global), sama dengan `guard::check_save` di jalur nyata. Dipanggil `karat-auth` lewat
/// [`karat_http::AuthEvents::precheck_authentication_log`] sebelum commit `Session.start`, supaya 501 pagar
/// `login_feed` tidak meninggalkan sesi yatim.
pub async fn precheck_authentication_log(ctx: &mut Ctx) -> FrappeResult<()> {
    let meta = karat_meta::get_meta(ctx, "Activity Log")
        .await
        .map_err(FrappeError::from)?;
    guard::precheck_save(ctx, &meta, Use::InternalInsert).await
}

/// Teks yang tidak berubah oleh `sanitize_html` (nh3 dengan tag yang diizinkan Frappe): selain pasangan
/// `<strong>`/`</strong>` (tag yang diizinkan tanpa atribut, dari `frappe.bold`), tidak ada `<`, `>`, `&`, atau NBSP
/// yang akan di-escape serializer.
pub fn sanitize_invariant(text: &str) -> bool {
    let rest = text.replace("<strong>", "").replace("</strong>", "");
    text.matches("<strong>").count() == text.matches("</strong>").count()
        && !rest.contains(['<', '>', '&', '\u{a0}'])
}

/// Insert satu dokumen Activity Log di transaksi request.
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
    st.doc.set("operation", Value::from(log.operation));
    // set_user_and_timestamp: frappe.session.user None (resume sesi kedaluwarsa) -> owner/modified_by NULL.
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
    // set_new_name: autoname kosong -> hash (Activity Log termasuk log_types, tanpa Document Naming Rule).
    crate::naming::set_new_name(ctx, &mut st.doc, &meta).await?;
    // validate: set_ip_address.
    if matches!(log.operation, "Login" | "Logout") {
        let ip = ctx.request_ip.clone().map_or(Value::Null, Value::Str);
        st.doc.set("ip_address", ip);
    }
    // _validate.
    st.flags.in_insert = true;
    validate::validate_mandatory(ctx, &st)?;
    validate::validate_data_fields(&st)?;
    validate::validate_selects(ctx, &mut st)?;
    // _sanitize_content: subject logout_feed (`frappe.bold`) tidak berubah oleh sanitize_html; nilai lain disanitasi
    // seperti savedocs (M3 S10).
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
    crate::db::db_insert(ctx, &mut st.doc, &meta).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subject_logout_tidak_berubah_oleh_sanitasi() {
        assert!(sanitize_invariant(
            "User Terbatas logged out: <strong>User Manually Logged Out</strong>"
        ));
        assert!(sanitize_invariant("Invalid login credentials"));
        assert!(!sanitize_invariant("A & B logged out: <strong>x</strong>"));
        assert!(!sanitize_invariant("<b>x</b> logged in"));
        assert!(!sanitize_invariant("<strong>x"));
    }
}
